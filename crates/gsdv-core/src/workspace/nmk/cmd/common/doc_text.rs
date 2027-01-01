//! The text of the documents themselves (`GET /nmk/doc`): one of any level, it with everything under
//! it, or all of an NS. Each level gives its own part: a step its section, a task what stands outside
//! its steps, so nothing comes twice. An agent reads the files; this is for who has none.
use super::super::{Handled, Out, refuse};
use super::docs::find;
use super::view::View;
use crate::nmk_spec::{step_body, task_text};
use crate::nmk_tree::{Level, rows, visible};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Which texts, e.g. {node: Some("shop#p1/t1"), below: true} for a task with its steps.
#[derive(Debug, Clone, Default)]
pub struct Texts {
    /// A repository, project, task or step; None for all of the NS.
    pub node: Option<String>,
    /// With everything under it.
    pub below: bool,
    /// One file of its `docs/` folder instead, by its name there, e.g. Some("ui/list.md").
    pub file: Option<String>,
}

/// One document to read, e.g. step a1 of t.md.
struct Part {
    /// What is known without its text, e.g. {"node": "shop#p1/t1/a1", "level": "step", …}.
    row: Value,
    /// Its level.
    level: Level,
    /// Its ID in the file, e.g. "a1b2c3" of a step.
    id: String,
    /// Its file, e.g. /…/spec/shop/gsdv-spec/ps/p1.app/t1.task-work.md.
    file: PathBuf,
}

/// The read of `ask` in the caller's NS, for the blocking pool. Example: a task with two steps and
/// `below` -> {"documents": [the task, both steps]}, each with its `text`.
pub(super) fn job(
    view: &View,
    workspace: &Path,
    ns: &str,
    ask: Texts,
) -> Result<Box<dyn FnOnce() -> Handled + Send>, Out> {
    if !view.loaded {
        return Err(refuse(
            "the document tree is not loaded yet; try again in a few seconds",
        ));
    }
    let rows = rows(view.requirements, view.ledger, view.graph);
    let root = ask.node.as_deref().map(|node| find(&rows, node));
    let root = root.transpose().map_err(refuse)?;
    if let Some(name) = ask.file {
        let root =
            root.ok_or_else(|| refuse("a file belongs to a document: /nmk/doc/NODE?file="))?;
        let row = &rows[root];
        let known = row.docs.iter().find(|file| file.name == name);
        let path = known
            .map(|file| workspace.join(&file.path))
            .ok_or_else(|| {
                let all: Vec<&str> = row.docs.iter().map(|file| file.name.as_str()).collect();
                let all = all.join(", ");
                refuse(format!("{} has no docs/{name}; there are: {all}", row.node))
            })?;
        let node = row.node.clone();
        return Ok(Box::new(move || {
            let text = std::fs::read_to_string(&path).map_err(|error| refuse(error.to_string()))?;
            Ok(out(json!({"node": node, "file": name, "text": text})))
        }));
    }
    let under = |at: usize, root: usize| {
        let parents = std::iter::successors(Some(at), |at| rows[*at].parent);
        parents.take(64).any(|up| up == root)
    };
    let of_ns = visible(&rows, |row| row.of_ns(ns) && !row.unlisted_from(ns));
    let wanted = |at: usize| match root {
        Some(root) if ask.below => under(at, root),
        Some(root) => at == root,
        None => of_ns[at],
    };
    let parts: Vec<Part> = rows
        .iter()
        .enumerate()
        .filter(|(at, row)| !row.reference && wanted(*at))
        .map(|(_, row)| Part {
            row: json!({
                "node": row.node,
                "level": row.level,
                "title": row.title,
                "parent": row.parent.map(|up| rows[up].node.as_str()),
                "completed": row.completed,
                "files": row.docs.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(),
            }),
            level: row.level,
            id: row
                .node
                .rsplit(['/', '#'])
                .next()
                .unwrap_or_default()
                .to_owned(),
            file: workspace.join(&row.document),
        })
        .collect();
    Ok(Box::new(move || {
        // The steps of a task are in one file.
        let mut read: BTreeMap<PathBuf, Result<String, String>> = BTreeMap::new();
        let documents: Vec<Value> = parts
            .into_iter()
            .map(|part| {
                let text = read.entry(part.file).or_insert_with_key(|path| {
                    std::fs::read_to_string(path).map_err(|error| error.to_string())
                });
                let text = text.as_ref().map_err(Clone::clone);
                let text = text.and_then(|text| own_text(text, part.level, &part.id));
                let mut row = part.row;
                match text {
                    Ok(text) => row["text"] = json!(text),
                    Err(error) => row["error"] = json!(error),
                }
                row
            })
            .collect();
        Ok(out(json!({ "documents": documents })))
    }))
}

/// What of its file `text` is the document's own. Example: a task file with an introduction and two steps
/// -> the introduction for the task, its section for a step.
fn own_text(text: &str, level: Level, id: &str) -> Result<String, String> {
    match level {
        Level::Step => step_body(text, id)
            .map(|body| body.trim().to_owned())
            .ok_or_else(|| format!("step {id} is no longer in its file")),
        Level::Task => Ok(task_text(text).concat().trim().to_owned()),
        _ => Ok(text.trim().to_owned()),
    }
}

/// A reply that only JSON readers get.
fn out(json: Value) -> Out {
    Out {
        text: String::new(),
        json,
    }
}
