//! Stable case names from a step's verification section.

use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;

/// A case committed in the step document, e.g. `marjie/k3f9`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Case {
    /// Fully qualified QA Feature name.
    pub feature: String,
    /// Verbatim performance target when this is a benchmark.
    pub target: Option<String>,
}

/// Read the declared cases from committed Markdown, e.g. heading `case {#k3f9}`
/// in step `marjie` -> Feature `marjie/k3f9`.
pub(crate) fn cases(text: &str, step: &str) -> Result<Vec<Case>> {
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
