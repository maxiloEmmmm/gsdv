//! A changed document is the work trigger: after each load NMK compares every node read from a
//! spec branch with the last one seen ([`crate::nmk_ledger::Ledger::see_docs`]), whoever
//! changed it (a spec command or a direct commit), and routes each changed, new or removed
//! node: nearest-ancestor owner, else the editing N's one M, else a 待确认 asking which M; never
//! dropped. A repository seen for the first time, or on another spec branch than before, is only
//! a baseline, except for the nodes gsdv itself just wrote there. A removed node's open changes
//! are cancelled first (a step deleted by a direct commit goes like `spec drop`).
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_ledger::{DocOutcome, DocRead, DocsRead, GIT_EDITOR};
use crate::workflow_load::SpecSource;
use serde_json::json;

/// How a node changed, for the mail, e.g. Added -> "新增".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// Its own text changed.
    Changed,
    /// It is new.
    Added,
    /// It is gone (with whatever was under it).
    Removed,
}

impl How {
    /// The word in the mail, e.g. Removed -> "删除了".
    fn word(self) -> &'static str {
        match self {
            Self::Changed => "改了",
            Self::Added => "新增了",
            Self::Removed => "删除了",
        }
    }
}

/// Whether node `node` is `top` or below it, by graph ID, e.g. ("shop#p1/t1/a1", "shop#p1")
/// -> true; ("shop#p10", "shop#p1") -> false.
pub(super) fn at_or_below(node: &str, top: &str) -> bool {
    node == top
        || node
            .strip_prefix(top)
            .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('#'))
}

/// A kind's word in the mail, e.g. Step -> "step".
fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Workspace => "工作区",
        Kind::Repo => "仓库规格",
        Kind::Project => "project",
        Kind::Task => "task",
        Kind::Step => "step",
    }
}

impl WorkspaceRuntime {
    /// Route the documents the installed load changed, once NMK runs on the workspace. Only
    /// repositories read from their spec branch count (a directory or an unread branch says
    /// nothing about the branch). Example: n1's add-step committed, the load has it -> the new
    /// step mailed to its task's M, the held reply gets {"node", "m"}; a step deleted by a
    /// direct commit with c6 open -> c6 cancelled, its M told.
    pub(super) fn nmk_route_docs(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return;
        };
        if view.engine() != crate::workspace::nmk_entry::EngineStage::Ready {
            return;
        }
        let facts = &view.facts;
        let read: BTreeMap<PathBuf, String> = facts
            .sources
            .iter()
            .filter(|(rel, _)| !facts.unread.contains_key(*rel))
            .filter_map(|(rel, source)| match source {
                SpecSource::Checkout { branch, .. } => Some((rel.clone(), branch.clone())),
                SpecSource::Directory => None,
            })
            .collect();
        // A branch that is known and has no spec: neither read nor failed.
        let bare: BTreeMap<PathBuf, String> = facts
            .spec_branches
            .iter()
            .filter(|(rel, _)| {
                !facts.sources.contains_key(*rel) && !facts.unread.contains_key(*rel)
            })
            .map(|(rel, branch)| (rel.clone(), branch.clone()))
            .collect();
        let mut nodes: Vec<DocRead> = Vec::new();
        // Position of each ID in `nodes`.
        let mut at_id: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for node in view
            .requirements
            .iter()
            .filter(|node| node.kind != Kind::Workspace && !node.spec_id.is_empty())
            .filter(|node| read.contains_key(&node.repo))
        {
            // Two nodes sharing an ID (e.g. folders p001.app and p001.shop) count as one,
            // their digests folded in load order; recorded one by one they would differ on
            // every load and re-route the node each time.
            match at_id.get(node.spec_id.as_str()) {
                Some(&at) => {
                    let one: &mut DocRead = &mut nodes[at];
                    one.digest = one.digest.rotate_left(1) ^ node.digest;
                    one.digest_with_ids = one.digest_with_ids.rotate_left(1) ^ node.digest_with_ids;
                }
                None => {
                    at_id.insert(&node.spec_id, nodes.len());
                    nodes.push(DocRead {
                        id: node.spec_id.clone(),
                        repo: node.repo.clone(),
                        digest: node.digest,
                        digest_with_ids: node.digest_with_ids,
                    });
                }
            }
        }
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let written = view
            .spec_replies
            .iter()
            .flat_map(|wait| wait.nodes.iter().cloned())
            .collect();
        let load = DocsRead {
            read,
            bare,
            nodes,
            written,
        };
        if !ledger.docs_differ(&load) {
            return;
        }
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let diff = ledger.see_docs(load);
        let at = crate::file_sink::now_ms();
        for node in &diff.removed {
            self.nmk_cancel_vanished(index, node);
            self.nmk_route_doc(index, node, How::Removed, at);
        }
        for node in &diff.changed {
            self.nmk_route_doc(index, node, How::Changed, at);
        }
        for node in &diff.added {
            self.nmk_route_doc(index, node, How::Added, at);
        }
        if !diff.removed.is_empty() {
            // Holds that waited for a change cancelled here are released.
            self.nmk_release_waits(index);
        }
    }

    /// Route one changed node, attributed to the held spec write that wrote it (else a direct
    /// commit), and note the outcome on that write's reply. Example: (s2 added by n1's held
    /// add-step) -> "n1 changed shop#p1/t1/s2: 新增了 step「导出」：新增导出" to m1, the reply
    /// gets {"node": s2, "m": "m1"}.
    fn nmk_route_doc(&mut self, index: usize, node: &str, how: How, at: u64) {
        let label = self
            .nmk_spec_node(index, node)
            .map(|found| format!("{}「{}」", kind_word(found.kind), found.label.trim()))
            .unwrap_or_else(|| node.to_owned());
        let view = self.slots[index].nmk.get_or_insert_default();
        // The latest held write about this node or a node above it (a task edit may rewrite
        // its steps); none: a direct commit.
        let wait = view
            .spec_replies
            .iter()
            .rposition(|wait| wait.nodes.iter().any(|n| at_or_below(node, n)));
        let (editor, why) = match wait.map(|at| &view.spec_replies[at]) {
            Some(wait) => (
                wait.editor.clone(),
                wait.why.clone().unwrap_or_else(|| "交给 NMK".to_owned()),
            ),
            None => (GIT_EDITOR.to_owned(), "直接提交到规格分支".to_owned()),
        };
        let text = format!("{}{label}：{why}", how.word());
        let outcome = match self.nmk_ledger_mut(index) {
            Ok(ledger) => ledger.route_or_ask(node, &editor, &text, at),
            Err(error) => {
                log::warn!("NMK could not route the change of {node}: {error}");
                return;
            }
        };
        let routed = match outcome {
            Ok(DocOutcome::Mailed(route)) => {
                json!({"node": node, "m": route.m, "change": route.change})
            }
            Ok(DocOutcome::Asked(question)) => json!({"node": node, "question": question}),
            Err(error) => {
                log::warn!("NMK could not route the change of {node}: {error}");
                json!({"node": node, "error": error.to_string()})
            }
        };
        if let Some(at) = wait
            && let Some(wait) = self.slots[index]
                .nmk
                .as_mut()
                .and_then(|view| view.spec_replies.get_mut(at))
        {
            match wait.value["routed"].as_array_mut() {
                Some(list) => list.push(routed),
                None => wait.value["routed"] = json!([routed]),
            }
        }
    }

    /// Cancel the open changes on a node a load no longer has, or below it, as `spec drop`
    /// would (a drop's own were cancelled with its commit already). Example: step 11d67a gone
    /// from task qkm7 with c6 open -> c6 cancelled by "gsdv", its M (and K) read why.
    fn nmk_cancel_vanished(&mut self, index: usize, node: &str) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let open: Vec<String> = ledger
            .changes
            .iter()
            .filter(|(_, change)| change.is_open() && at_or_below(&change.node, node))
            .map(|(id, _)| id.clone())
            .collect();
        for change in open {
            let reason = format!("{node} 已从规格中删除");
            if let Err(error) = self.nmk_cancel_change(index, &change, "gsdv", &reason) {
                log::warn!("NMK could not cancel {change} of a deleted node: {error}");
            }
        }
    }
}
