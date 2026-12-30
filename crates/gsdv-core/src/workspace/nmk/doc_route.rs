//! A changed document is the work trigger: after each load NMK compares every node read from a
//! spec branch with the last one seen ([`crate::nmk_ledger::Ledger::see_docs`]), whoever
//! changed it (a spec command or a direct commit), and routes each changed, new or removed
//! node: nearest-ancestor owner, else the editing N's one M. Steps nobody owns are asked about: by
//! the main dialogue or N that wrote them, whose reply tells it to; else (a direct commit, a save in
//! the editor, a plain agent) by one 待确认 ([`crate::nmk_ledger::Ledger::ask_which_m`]). A repository seen for the first time, or on another spec branch than before, is only
//! a baseline, except for the nodes gsdv itself just wrote there. A removed node's open changes
//! are cancelled first (a step deleted by a direct commit goes like `spec drop`).
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_ledger::{DocRead, DocsRead, GIT_EDITOR, Idle, Reach, at_or_below};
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
            .flat_map(|wait| {
                let ns = ledger.agents.get(&wait.editor).map(|agent| &agent.ns);
                wait.nodes
                    .iter()
                    .map(move |node| (node.clone(), ns.cloned()))
            })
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
        // Changed nodes without an M, each with the held write it came from.
        let mut unowned = Vec::new();
        for node in &diff.removed {
            self.nmk_cancel_vanished(index, node);
            self.nmk_forget_joint(index, node);
            unowned.extend(self.nmk_route_doc(index, node, How::Removed, at));
        }
        for node in &diff.changed {
            unowned.extend(self.nmk_route_doc(index, node, How::Changed, at));
        }
        for node in &diff.added {
            unowned.extend(self.nmk_route_doc(index, node, How::Added, at));
        }
        self.nmk_without_m(index, unowned, at);
        if !diff.removed.is_empty() {
            // Holds that waited for a change cancelled here are released.
            self.nmk_release_waits(index);
        }
    }

    /// Route one changed node, attributed to the held spec write that wrote it (else a direct
    /// commit), and note the M it went to on that write's reply; without an M it comes back with
    /// the write's position. Example: (s2 added by n1's held add-step) -> "n1 changed
    /// shop#p1/t1/s2: 新增了 step「导出」：新增导出" to m1, the reply gets {"node": s2, "m": "m1"};
    /// s2 inactive -> no mail, the reply gets "inactive"; without an acceptance case -> none either,
    /// "no_case" gets it; no M -> Some((s2, Some(0))).
    fn nmk_route_doc(
        &mut self,
        index: usize,
        node: &str,
        how: How,
        at: u64,
    ) -> Option<(String, Option<usize>)> {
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
        // A removed node has only what was said about it.
        let found = self.nmk_spec_node(index, node);
        let idle = match (self.nmk_ledger(index), found) {
            (Ok(ledger), Some(found)) => ledger.idle(found),
            (Ok(ledger), None) => (!ledger.active(node)).then_some(Idle::NotBegun),
            (Err(_), _) => Some(Idle::NotBegun),
        };
        let lacks = match idle {
            Some(Idle::NoCase) => Some("no_case"),
            Some(Idle::NoJointCase) => Some("no_joint_case"),
            Some(Idle::NotBegun) | None => None,
        };
        if let Some(lacks) = lacks {
            // Its M hears of it with the first case.
            let view = self.slots[index].nmk.as_mut();
            if let Some(wait) = wait.and_then(|at| view?.spec_replies.get_mut(at)) {
                match wait.value[lacks].as_array_mut() {
                    Some(list) => list.push(json!(node)),
                    None => wait.value[lacks] = json!([node]),
                }
            }
            return None;
        }
        if idle.is_some() {
            // Only a document so far: its M reads it when it likes.
            let view = self.slots[index].nmk.as_mut();
            if let Some(wait) = wait.and_then(|at| view?.spec_replies.get_mut(at)) {
                let top = wait.value["inactive"].as_str();
                if how != How::Removed && top.is_none_or(|top| node.len() < top.len()) {
                    wait.value["inactive"] = json!(node);
                }
            }
            return None;
        }
        let routed = self.nmk_ledger_mut(index).and_then(|ledger| {
            // The write sends the work out: its editor dispatches this document.
            ledger.dispatch(node, &editor, Reach::Own, at);
            ledger
                .route_doc_change(node, &editor, &text, at)
                .map_err(|error| error.to_string())
        });
        match routed {
            Ok(Some(route)) => {
                let view = self.slots[index].nmk.as_mut();
                if let Some(wait) = wait.and_then(|at| view?.spec_replies.get_mut(at)) {
                    let routed = json!({"node": node, "m": route.m, "change": route.change});
                    match wait.value["routed"].as_array_mut() {
                        Some(list) => list.push(routed),
                        None => wait.value["routed"] = json!([routed]),
                    }
                }
                None
            }
            Ok(None) => Some((node.to_owned(), wait)),
            Err(error) => {
                log::warn!("NMK could not route the change of {node}: {error}");
                None
            }
        }
    }

    /// The changed nodes without an M, each with the held write it came from. A main dialogue or N
    /// is talking with the user: its reply tells it what to ask now. For every other change gsdv
    /// asks in 待确认. Example: n3's add-step under a task without M -> its reply's `without_m` gets
    /// [{"node": "shop#p1/t1", "steps": 1, "hint": "…"}], no item; the same step by a direct commit
    /// -> d1; by a plain agent -> d1 and `asked` {"node": …, "question": "d1"}.
    fn nmk_without_m(&mut self, index: usize, unowned: Vec<(String, Option<usize>)>, at: u64) {
        let slot = &mut self.slots[index];
        let (Some(view), Ok(ledger)) = (slot.nmk.as_mut(), slot.data.nmk_ledger.get()) else {
            return;
        };
        let mut nobody: Vec<(String, Option<usize>)> = Vec::new();
        let mut asked: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (node, wait) in unowned {
            let talking = wait.filter(|&at| {
                let editor = view.spec_replies.get(at).map(|wait| &wait.editor);
                editor.is_some_and(|editor| ledger.agents.contains_key(editor))
            });
            match talking {
                Some(wait) => asked.entry(wait).or_default().push(node),
                None => nobody.push((node, wait)),
            }
        }
        for (wait, nodes) in asked {
            let found = ledger.without_m(&nodes, &view.requirements);
            view.spec_replies[wait].value["without_m"] = found
                .iter()
                .map(|one| json!({"node": one.node, "steps": one.steps, "hint": one.hint()}))
                .collect();
        }
        if nobody.is_empty() {
            return;
        }
        let nodes: Vec<String> = nobody.iter().map(|(node, _)| node.clone()).collect();
        match self.nmk_ledger_and_docs(index) {
            Ok((ledger, docs)) => ledger.ask_which_m(&nodes, docs, at),
            Err(error) => return log::warn!("NMK could not ask which M: {error}"),
        }
        let slot = &mut self.slots[index];
        let (Some(view), Ok(ledger)) = (slot.nmk.as_mut(), slot.data.nmk_ledger.get()) else {
            return;
        };
        for (node, wait) in nobody {
            if let Some(wait) = wait.and_then(|at| view.spec_replies.get_mut(at))
                && let Some(question) = ledger.covering_item(&node)
            {
                wait.value["asked"] = json!({"node": node, "question": question});
            }
        }
    }

    /// Bring what the ledger says about the documents in line with them and with itself: the
    /// "which M" items ([`crate::nmk_ledger::Ledger::route_changes`]) and the names of the
    /// documents' N. Runs after each load and each change of the ledger, writes only what differs.
    /// Example: d1 on a task whose last step was ticked by a direct commit -> d1 withdrawn; task
    /// 「导出」 renamed -> its N is named so too.
    pub(super) fn nmk_follow_docs(&mut self, index: usize) {
        let slot = &self.slots[index];
        let Some(view) = slot.nmk.as_ref() else {
            return;
        };
        let rev = slot.data.nmk_ledger.rev();
        if view.engine() != crate::workspace::nmk_entry::EngineStage::Ready
            || !view.facts.loaded
            || view.followed == Some(rev)
        {
            return;
        }
        let Ok(ledger) = slot.data.nmk_ledger.get() else {
            return;
        };
        let routes = ledger.route_changes(&view.requirements);
        let titles: BTreeMap<String, String> = ledger
            .agents
            .iter()
            .filter_map(|(id, agent)| {
                let node = agent.node.as_deref()?;
                let title = view
                    .requirements
                    .iter()
                    .find(|doc| doc.spec_id == node)?
                    .title();
                (title != agent.label).then(|| (id.clone(), title.to_owned()))
            })
            .collect();
        if !(routes.is_empty() && titles.is_empty())
            && let Ok(ledger) = self.nmk_ledger_mut(index)
        {
            ledger.change_routes(routes, crate::file_sink::now_ms());
            ledger.follow_titles(&titles);
        }
        let slot = &mut self.slots[index];
        if let Some(view) = slot.nmk.as_mut() {
            view.followed = Some(slot.data.nmk_ledger.rev());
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
