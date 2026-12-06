//! Stable case names from a step's verification section.

use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;

/// A case committed in the step document, e.g. `marjie/k3f9`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Fully qualified QA Feature name.
    pub feature: String,
    /// Verbatim performance target when this is a benchmark.
    pub target: Option<String>,
}

/// Read the declared cases from committed Markdown, e.g. heading `case {#k3f9}`
/// in step `marjie` -> Feature `marjie/k3f9`.
pub fn cases(text: &str, step: &str) -> Result<Vec<Case>> {
    let body = super::nmk_profile_facts::step_body(text, step).context("step not found")?;
    let mut verification = false;
    let mut seen = false;
    let mut all = BTreeMap::new();
    for line in body.lines() {
        if let Some(title) = line.strip_prefix("### ") {
            verification = title.trim() == "需要验证如下";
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
            let target = if title.starts_with("benchmark ") {
                let (title, target) = title
                    .split_once(" 需要达到 ")
                    .context("benchmark needs a target")?;
                if !title.ends_with(" case") || target.trim().is_empty() {
                    bail!("invalid benchmark case title: {title}");
                }
                Some(target.to_owned())
            } else if title.ends_with(" case") {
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
            lint(title, ledger, paths, false)?;
            lint(body, ledger, paths, false)?;
            let step = loop {
                let candidate = format!("{:06x}", rand::random::<u32>() & 0x00ff_ffff);
                if !doc.contains(&candidate) {
                    break candidate;
                }
            };
            let body = assign_cases(body, "", ledger, paths)?;
            Ok((
                format!(
                    "{}\n\n## [ ]{step} {}\n{}\n",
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
                    lint(new, ledger, paths, false)?;
                    return Ok((new.clone(), id.to_owned(), false));
                }
                bail!("the old fragment must contain text");
            }
            let scope = match node.kind {
                Step => super::nmk_profile_facts::step_body(doc, id).context("step not found")?,
                Task => doc
                    .split_inclusive('\n')
                    .scan(0, |offset, line| {
                        let start = *offset;
                        *offset += line.len();
                        Some((start, line))
                    })
                    .find(|(_, line)| line.starts_with("## "))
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
            lint(new, ledger, paths, false)?;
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
                unticked = doc[header_start..scope_start].starts_with("## [x]")
                    || doc[header_start..scope_start].starts_with("## [X]");
                if unticked {
                    next.replace_range(header_start + 4..header_start + 5, " ");
                }
            }
            Ok((next, id.to_owned(), unticked))
        }
    }
}

/// Check the fragment for active ledger IDs, generated headings, and Suite implementation detail.
fn lint(
    fragment: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
    verification: bool,
) -> Result<()> {
    for (line_no, line) in fragment.lines().enumerate() {
        let line = line.trim_start();
        let words = line
            .split(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '/' | '-')));
        if line.starts_with("## ") && (line.starts_with("## [") || verification) {
            bail!("line {} changes the generated step heading", line_no + 1);
        }
        for term in words.filter(|term| !term.is_empty()) {
            if ledger.contains(term) {
                bail!("line {} contains NMK ledger ID {term}", line_no + 1);
            }
            if verification && (paths.contains(term) || term.starts_with("qa-")) {
                bail!("line {} describes Suite implementation", line_no + 1);
            }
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
        .skip_while(|line| line.trim() != "### 需要验证如下")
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
    for line in body.split_inclusive('\n') {
        if let Some(title) = line.strip_prefix("### ") {
            current = title.trim() == "需要验证如下";
            if current && std::mem::replace(&mut seen, true) {
                bail!("step already has a verification section");
            }
        }
        if !current {
            added.push_str(line);
            continue;
        }
        lint(line, ledger, paths, true)?;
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
    let wrapped = format!("## [ ]spec00 example\n{added}");
    cases(&wrapped, "spec00")?;
    Ok(added)
}

/// Toggle the step heading's generated checkbox, e.g. `## [ ]marjie` becomes checked.
pub fn tick(text: &str, step: &str) -> Option<String> {
    let body = super::nmk_profile_facts::step_body(text, step)?;
    let body_start = body.as_ptr() as usize - text.as_ptr() as usize;
    let header_start = text[..body_start]
        .trim_end_matches('\n')
        .rfind('\n')
        .map_or(0, |at| at + 1);
    if !text[header_start..body_start].starts_with("## [ ]") {
        return None;
    }
    let mut next = text.to_owned();
    next.replace_range(header_start + 4..header_start + 5, "x");
    Some(next)
}
