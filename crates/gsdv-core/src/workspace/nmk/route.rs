//! One M per intent line: gsdv, not an LLM, decides which M a change belongs to. The intent
//! is read from the documents ([`crate::spec_graph::Graph::intent`]); the ledger maps it to its
//! M ([`crate::nmk_model::NmkState::route_intent`], created on first sight) and every M command
//! is checked against that record. A change without an intent goes to no M: it is held for its
//! intent at the anchor ([`crate::spec_graph::Graph::intent_anchor`]), one pending item per
//! anchor in the anchor's N, until a spec load gives it one. Older ledgers keep their changes
//! with m1 and seed the intents of those changes as their nodes become readable.
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{NmkRequirement, NmkTaskKind};
use crate::nmk_scheduler::Pick;
use crate::nmk_socket::Reply;
use serde_json::{Value, json};

/// Where gsdv routes a change, read from the latest load: its intent, or the anchor where the
/// missing intent belongs. Example: a step under a project with `意图：dark-mode` ->
/// Intent("dark-mode"); one under a project without -> Held {anchor: "shop-web#p003", n: its N}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Route {
    /// The intent the documents give the node, e.g. "dark-mode".
    Intent(String),
    /// No intent anywhere up the chain (nor in the repository's root.md).
    Held {
        /// Graph ID of the anchor node (or the repository prefix for a repository N), e.g.
        /// "shop-web#p003".
        anchor: String,
        /// The anchor's N, which owns the pending item, e.g. "n-shop-web-p003".
        n: String,
    },
}

impl Route {
    /// The intent, if any. Example: Intent("dark-mode") -> Some("dark-mode"); Held -> None.
    fn intent(&self) -> Option<&str> {
        match self {
            Self::Intent(intent) => Some(intent),
            Self::Held { .. } => None,
        }
    }
}

impl WorkspaceRuntime {
    /// Where a change of `source` goes, from the latest load: the node's intent, else its
    /// repository's (root.md); none -> held at the intent anchor (the repository root for a
    /// node outside the graph, such as a repository N).
    /// Example: shop-web#p002/t001/a1b2c3 with p002 `意图：dark-mode` -> Intent("dark-mode");
    /// shop-web#p003/t002/d4e5f6 with none -> Held {anchor: "shop-web#p003", n: "n-…-p003"}.
    pub(super) fn nmk_route_of(&self, index: usize, source: &NmkRequirement) -> Route {
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let (intent, anchor) = match graph.find(&source.spec_id) {
            Some(at) => (
                graph.intent(at).map(str::to_owned),
                graph.nodes[graph.intent_anchor(at)].id.clone(),
            ),
            None => (
                graph.repo_intents.get(&source.repo).cloned(),
                self.nmk_repo_anchor(index, source),
            ),
        };
        if let Some(intent) = intent {
            return Route::Intent(intent);
        }
        let n = self
            .nmk_requirements(index)
            .iter()
            .find(|node| node.spec_id == anchor)
            .map_or_else(|| source.id.clone(), |node| node.id.clone());
        Route::Held { anchor, n }
    }

    /// The anchor of a node outside the graph: its repository's root node, e.g. "shop-web"; the
    /// node's own ID when the repository has no projected root.
    fn nmk_repo_anchor(&self, index: usize, source: &NmkRequirement) -> String {
        self.nmk_requirements(index)
            .iter()
            .find(|node| {
                node.kind == data::WorkflowAgentTargetKind::Repo && node.repo == source.repo
            })
            .map_or_else(|| source.spec_id.clone(), |node| node.spec_id.clone())
    }

    /// Open a change for `source` and route it (the one routing entry of every submit): to its
    /// intent's M (journal `route`, and `manager_created` for a new M), or held for its intent
    /// at the anchor. Example: c7 under dark-mode -> ("c7", Intent("dark-mode")), m2 created;
    /// c8 under p003 -> ("c8", Held {anchor: "shop-web#p003", …}) with its Route hold.
    pub(super) fn nmk_open_change(
        &mut self,
        index: usize,
        source: &NmkRequirement,
        kind: NmkTaskKind,
        text: &str,
    ) -> Result<(String, Route), String> {
        let route = self.nmk_route_of(index, source);
        let (change_id, created) =
            self.slots[index]
                .data
                .nmk
                .submit_change(source, kind, text, route.intent())?;
        match &route {
            Route::Intent(_) => self.nmk_journal_route(index, &change_id, "submit", created),
            Route::Held { anchor, n } => {
                self.nmk_hold(
                    index,
                    &change_id,
                    BlockedAction::Route {
                        anchor: anchor.clone(),
                        n: n.clone(),
                    },
                    "",
                );
            }
        }
        self.mark_nmk_topology_dirty(index);
        Ok((change_id, route))
    }

    /// Journal that a change went to its intent's M (`by`: "submit" or "load"), and the M
    /// created for it. Example: ("c7", "submit", Some("m2")) -> rows `route` and
    /// `manager_created`.
    fn nmk_journal_route(&self, index: usize, change_id: &str, by: &str, created: Option<String>) {
        let path = &self.slots[index].data.path;
        let change = &self.slots[index].data.nmk.changes[change_id];
        nmk_journal::record(
            path,
            NmkEvent::Route,
            json!({"change": change_id, "intent": change.intent, "manager": change.manager,
                "by": by}),
        );
        if let Some(manager) = created {
            nmk_journal::record(
                path,
                NmkEvent::ManagerCreated,
                json!({"manager": manager, "intent": change.intent, "change": change_id}),
            );
        }
    }

    /// The reply of a submit held for its intent: no M, where the intent goes, what waits there,
    /// and what to tell the user. Example: c8 under shop-web#p003 -> {"change_id":"c8",
    /// "manager":null, "held":{"anchor":"shop-web#p003","n":"n-…-p003","waiting":["c8"]}, …}.
    pub(super) fn nmk_held_reply(
        &self,
        index: usize,
        change_id: &str,
        actor: &str,
        anchor: &str,
        n: &str,
    ) -> Value {
        let state = &self.slots[index].data.nmk;
        let waiting = crate::nmk_digest::intent_waiting(state, anchor);
        let place = if n == actor {
            "就在你这里（你的待确认项）".to_owned()
        } else {
            let path = self
                .nmk_requirement(index, n)
                .map_or(n, |node| node.path.as_str());
            format!("在 {path}（{n}）的 N 那里")
        };
        let next = format!(
            "{change_id} 没有意图，gsdv 没有把它交给任何 M。{anchor} 下所有没有意图的变更合成一条待确认项「{}」，{place}：在那里和用户商定意图 ID，起草 `spec edit` 在 {anchor} 的正文加一行 `意图：<id>`；用户 done、规格加载后 gsdv 把它们一起交给该意图的 M，到时你会收到通知。告诉用户这一点；这一项没有 [继续]，done 不放行它，你这里不用做别的（之后的 amend 会随它一起交给 M）。",
            crate::nmk_digest::intent_line(state, anchor)
        );
        json!({"change_id": change_id, "manager": Value::Null, "source_n": actor,
            "held": {"anchor": anchor, "n": n, "waiting": waiting}, "next": next})
    }

    /// Hand a routed change to its M as a submit: smoke and research go straight to a K (gsdv
    /// picks it), development reaches the M with the K portrait. The submit says the current
    /// plan and carries the amendments made while it was held, so the M starts from the latest
    /// document. `from` names who submitted, e.g. "n-…-a1b2c3".
    /// Example: c7 development plan 0 from the step N -> m2 gets "submit c7 development plan 0
    /// from n-…; intent=dark-mode; …" with the portrait; c8 released on plan 1 -> "submit c8 …
    /// plan 1 …\nAmendments while it waited for its intent:\n- …".
    pub(super) fn nmk_deliver_submit(
        &mut self,
        index: usize,
        change_id: &str,
        from: &str,
    ) -> Reply {
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(change_id).ok_or("Unknown change")?;
        let (manager, kind, plan) = (change.manager.clone(), change.kind, change.plan_round());
        let intent = change.intent.clone().unwrap_or_default();
        let source_n = change.source_n.clone();
        let (path, document, repo) = self
            .nmk_requirement(index, change.target())
            .map(|node| {
                (
                    node.path.clone(),
                    node.document.display().to_string(),
                    Some(node.repo.clone()),
                )
            })
            .unwrap_or_else(|| (change.target().to_owned(), String::new(), None));
        let mut text = change.text.clone();
        if !change.amendments.is_empty() {
            text.push_str("\nAmendments while it waited for its intent (the plan is ");
            text.push_str(&format!("{plan}):"));
            for amendment in &change.amendments {
                text.push_str(&format!("\n- {amendment}"));
            }
        }
        if kind != NmkTaskKind::Development {
            // Smoke and research have one obvious owner; dispatch without an M turn.
            let worker = match crate::nmk_scheduler::pick_worker(state, &manager, change_id) {
                Pick::Existing(worker) => worker,
                Pick::New => self.slots[index].data.nmk.create_worker(&manager, "")?,
            };
            let instructions = format!("{text}\nRequirement: {path} ({document}).");
            let mut response = self.nmk_assign(
                index,
                &manager,
                change_id,
                &worker,
                instructions,
                Some(plan),
                &manager,
            )?;
            response["source_n"] = json!(source_n);
            response["manager"] = json!(manager);
            response["intent"] = json!(intent);
            return Ok(response);
        }
        let hint = repo.and_then(|repo| self.nmk_dirty_hint(index, &repo));
        // M picks the K for development; the submit reaches it together with the portrait.
        let submit = format!(
            "submit {change_id} {kind} plan {plan} from {from}; intent={intent}; node={path}; document={document}\n{text}\nDispatch it with `gsdv nmk dispatch {change_id} TEXT --plan {plan} --to K` or `--new`."
        );
        self.nmk_profile_request(
            index,
            change_id,
            super::profile::ProfileFor::Submit {
                manager: manager.clone(),
                plan,
                text: submit,
            },
        );
        let mut reply = json!({"change_id": change_id, "manager": manager, "intent": intent,
            "source_n": source_n});
        if let Some(hint) = hint {
            reply["shared_uncommitted"] = json!(hint);
        }
        Ok(reply)
    }

    /// Seed the intents of changes from older ledgers, change by change once its node is
    /// readable (no global flag: a repository that could not be read at one load is seeded at
    /// a later one). The change stays with its M; the intent line goes to that M unless it has
    /// one. Example: c3 {m1, no intent} on a step of export-csv -> c3.intent export-csv,
    /// intents {export-csv: m1}, journal `intent_seeded`.
    pub(super) fn nmk_seed_intents(&mut self, index: usize) {
        let state = &self.slots[index].data.nmk;
        let seeds: Vec<(String, String)> = state
            .changes
            .iter()
            .filter(|(_, change)| !change.manager.is_empty() && change.intent.is_none())
            .filter_map(|(id, change)| {
                let source = self.nmk_requirement(index, change.target())?;
                let intent = self.nmk_route_of(index, source).intent()?.to_owned();
                Some((id.clone(), intent))
            })
            .collect();
        let path = self.slots[index].data.path.clone();
        let mut seeded = false;
        for (change_id, intent) in seeds {
            let state = &mut self.slots[index].data.nmk;
            if state.seed_intent(&change_id, &intent) {
                seeded = true;
                nmk_journal::record(
                    &path,
                    NmkEvent::IntentSeeded,
                    json!({"change": change_id, "intent": intent,
                        "manager": state.changes[&change_id].manager}),
                );
            }
        }
        if seeded {
            self.mark_workspace_store_dirty();
        }
    }

    /// After a spec load: every change held for its intent whose node now has one goes to that
    /// intent's M as a submit (journal `route` by "load"), and its N hears where it went; one
    /// whose anchor moved is held at the new anchor (its pending item follows). A held change
    /// whose node left the workflow stays as it is. Nothing runs while the workspace is paused
    /// (the resume runs it).
    /// Example: `意图：misc-fix` written in shop-web#p003 -> c8 and c11 go to m3 (created), the
    /// item in p003's N disappears, each step N hears "c8 已按意图 misc-fix 交给 m3".
    pub(super) fn nmk_route_held(&mut self, index: usize) {
        if self.slots[index].data.nmk.environment_pause.is_some()
            || *self.workspace_store_paused.borrow()
        {
            return;
        }
        let state = &self.slots[index].data.nmk;
        let held: Vec<(String, BlockedAction, Route)> = state
            .blocks()
            .filter(|(_, change, _)| change.open())
            .filter(|(_, _, block)| matches!(block.action, BlockedAction::Route { .. }))
            .filter_map(|(id, change, block)| {
                let source = self.nmk_requirement(index, change.target())?;
                let route = self.nmk_route_of(index, source);
                Some((id.to_owned(), block.action.clone(), route))
            })
            .collect();
        for (change_id, old, route) in held {
            match route {
                Route::Intent(intent) => self.nmk_release_held(index, &change_id, &intent),
                Route::Held { anchor, n } => {
                    let moved = BlockedAction::Route { anchor, n };
                    if moved != old {
                        self.nmk_unhold(index, &change_id, &old);
                        self.nmk_hold(index, &change_id, moved, "");
                    }
                }
            }
        }
    }

    /// Give one held change to its intent's M and tell its N. Example: ("c8", "misc-fix") ->
    /// m3 created, m3 gets "submit c8 …", the step N hears "c8 已按意图 misc-fix 交给 m3".
    fn nmk_release_held(&mut self, index: usize, change_id: &str, intent: &str) {
        let state = &mut self.slots[index].data.nmk;
        let (manager, created) = match state.release_route(change_id, intent) {
            Ok(routed) => routed,
            Err(error) => {
                log::warn!("route {change_id}: {error}");
                return;
            }
        };
        let source = state.changes[change_id].source_n.clone();
        self.nmk_journal_route(index, change_id, "load", created.then(|| manager.clone()));
        self.mark_nmk_topology_dirty(index);
        let delivered = self.nmk_deliver_submit(index, change_id, &source);
        if let Err(error) = &delivered {
            log::warn!("deliver {change_id} to {manager}: {error}");
        }
        self.nmk_notify(
            index,
            &source,
            None,
            MailEntry::new(
                None,
                format!(
                    "{change_id} 已按意图 {intent} 交给 {manager}：规格里写好了意图，gsdv 把这个变更（连同等待期间的 amend）交给了这条线的 M。告诉用户；之后照常等交付。"
                ),
            ),
        );
    }

    /// The Ms with open changes on `actor`'s node or below it (any node for the workspace N),
    /// for news about that subtree. Example: a task N whose steps have c7 {m2} and c9 {m3}
    /// -> ["m2", "m3"]; nothing open below it -> [].
    pub(super) fn nmk_managers_under(&self, index: usize, actor: &str) -> Vec<String> {
        let state = &self.slots[index].data.nmk;
        let within = self
            .nmk_requirement(index, actor)
            .map(|node| node.spec_id.clone());
        let mut managers: Vec<String> = state
            .changes
            .values()
            .filter(|change| change.open() && !change.manager.is_empty())
            .filter(|change| {
                actor == crate::nmk_model::WORKSPACE_N
                    || within.as_deref().is_some_and(|owner| {
                        self.nmk_requirement(index, change.target())
                            .is_some_and(|node| {
                                crate::nmk_model::NmkState::spec_id_within(&node.spec_id, owner)
                            })
                    })
            })
            .map(|change| change.manager.clone())
            .collect();
        managers.sort();
        managers.dedup();
        managers
    }
}
