//! `gsdv nmk show`: each role's own slice of the ledger, small enough to read in one go.
use super::*;
use serde_json::{Value, json};

impl WorkspaceRuntime {
    /// Build the caller's view, e.g. K -> its assignments, peers and answers.
    pub(in crate::workspace::nmk) fn nmk_show(
        &self,
        index: usize,
        actor: &str,
        change: Option<&str>,
    ) -> Reply {
        let state = &self.slots[index].data.nmk;
        if let Some(id) = change {
            let record = state.changes.get(id).ok_or("Unknown change")?;
            // An M sees only its own changes; another M's appear in its portraits' conflicts.
            if state.managers.contains_key(actor) {
                state.change_of_manager(actor, id)?;
            }
            let related = record.source_n == actor
                || record.manager == actor
                || record.workers.contains(actor)
                || record.node.as_deref() == Some(actor);
            if !related {
                return Err("This change is not yours".into());
            }
            // Open decisions of the change's N, so M sees what that N already has in flight
            // before it escalates the same thing (O-45), and a K depends on the decision already
            // asked.
            let decisions = self.nmk_decisions_of(index, &record.source_n);
            // The spec this plan works from (O-54): a K's own plan, else the current one.
            let worker = state.workers.contains_key(actor);
            let plan = if worker {
                record.dispatch_rounds.get(actor).copied().unwrap_or(0)
            } else {
                record.plan_round()
            };
            let spec = self.nmk_plan_spec_json(index, record, plan);
            let node = if worker {
                self.nmk_worker_node_json(index, record.target(), &spec)
            } else {
                self.nmk_node_json(index, record.target())
            };
            // The standing facts that hold for the step (a narrower node's key wins) and the
            // branch the change lands in (gsdv's setting; fixed once the change was cut).
            let standing = self.nmk_standing(index, record.target());
            let target_branch = record
                .base
                .as_ref()
                .map(|lane| lane.branch.clone())
                .or_else(|| {
                    let node = self.nmk_requirement(index, record.target())?;
                    self.nmk_node_lane(index, node).ok().map(|lane| lane.branch)
                });
            let mut view = json!({"change_id":id,"plan":record.plan_round(),"change":record,
                "node":node,"spec":spec,"node_decisions":decisions,"target_branch":target_branch,
                "standing":{"测试环境": standing.env, "约定": standing.rules}});
            if worker {
                // The K's own assignment, as its recovery summary points here for it: its
                // instructions (or the change text), private worktree and branch.
                view["assignment"] = json!({"instructions":record.instructions.get(actor).unwrap_or(&record.text),
                    "worktree":state.worktrees.get(actor).map(|tree| &tree.path),
                    "branch":record.branches.get(actor)});
            }
            return Ok(view);
        }
        let common = json!({"agent_id":actor,
            "storage_paused":*self.workspace_store_paused.borrow(),
            "environment_pause":state.environment_pause});
        let mut view = if state.managers.contains_key(actor) {
            self.nmk_manager_view(index, actor)
        } else if state.workers.contains_key(actor) {
            self.nmk_worker_view(index, actor)
        } else {
            self.nmk_n_view(index, actor)
        };
        if let (Some(view), Some(common)) = (view.as_object_mut(), common.as_object()) {
            view.extend(common.clone());
        }
        Ok(view)
    }

    /// Path and document of a requirement, e.g. n-…-bbbbbb -> {path:"Root / Search", document:"…"}.
    fn nmk_node_json(&self, index: usize, id: &str) -> Value {
        self.nmk_requirements(index)
            .iter()
            .find(|n| n.id == id)
            .map(|n| json!({"id":n.id,"kind":n.kind,"path":n.path,"document":n.document,"has_children":n.has_children}))
            .unwrap_or(Value::Null)
    }

    /// A K's view of the node behind a change: without the latest `document` when the plan has a
    /// spec snapshot, so the K reads the step only from `spec` (O-54).
    /// Example: c31 plan 0 with a snapshot -> {id, kind, path, has_children} (no document).
    fn nmk_worker_node_json(&self, index: usize, id: &str, spec: &Value) -> Value {
        let mut node = self.nmk_node_json(index, id);
        if !spec.is_null()
            && let Some(fields) = node.as_object_mut()
        {
            fields.remove("document");
        }
        node
    }

    /// M: the intent lines it owns, its open changes with plans, its K roster and queues,
    /// pending questions and integration.
    fn nmk_manager_view(&self, index: usize, manager: &str) -> Value {
        let state = &self.slots[index].data.nmk;
        let path = &self.slots[index].data.path;
        let open: BTreeMap<_, _> = state
            .changes
            .iter()
            .filter(|(_, c)| c.manager == manager && c.open())
            .map(|(id, c)| {
                (id, json!({"plan":c.plan_round(),"kind":c.kind,"source_n":c.source_n,
                    "node":self.nmk_node_json(index, c.target()),"text":c.text,"amendments":c.amendments,
                    "workers":c.current_workers(),"instructions":c.instructions,
                    "results":c.results,"merges":c.merges,
                    "reviews":c.reviews,"blocks":c.blocks,"verify":c.verify,
                    "awaited":state.awaits.contains(id)}))
            })
            .collect();
        let accepted: Vec<_> = state
            .changes
            .iter()
            .filter(|(_, c)| c.manager == manager && c.accepted())
            .map(|(id, _)| id)
            .collect();
        // Cancelled by their N (terminal, not landed): no more work, holds or questions.
        let cancelled: BTreeMap<_, _> = state
            .changes
            .iter()
            .filter(|(_, c)| c.manager == manager)
            .filter_map(|(id, c)| Some((id, c.cancelled.as_ref()?)))
            .collect();
        let workers: BTreeMap<_, _> = state
            .workers
            .iter()
            .filter(|(_, k)| k.manager == manager)
            .map(|(id, k)| {
                (id, json!({"label":k.label,"parked":k.parked,
                    "running":self.nmk_host_running(index, id),"busy":self.nmk_node_busy(path, id),
                    "free":crate::nmk_scheduler::worker_free(state, id),
                    "active":state.active_assignment(id),"queued":state.queued_assignments(id),
                    "unhealthy":state.unhealthy.get(id),"worktree":state.worktrees.get(id).map(|t| &t.path)}))
            })
            .collect();
        let questions: BTreeMap<_, _> = state
            .manager_questions
            .iter()
            .filter(|(_, q)| q.manager == manager && state.manager_question_pending(q))
            .collect();
        let decisions: BTreeMap<_, _> = state
            .decisions
            .iter()
            .filter(|(_, d)| d.manager == manager && state.decision_pending(d))
            .collect();
        // The intent lines gsdv routes to this M.
        let intents: Vec<&String> = state
            .intents
            .iter()
            .filter(|(_, owner)| *owner == manager)
            .map(|(intent, _)| intent)
            .collect();
        json!({"role":"m","intents":intents,"changes":open,"accepted":accepted,"cancelled":cancelled,"workers":workers,
        "pending_questions":questions,"pending_decisions":decisions,
        "land_queue":state.land_queue,
        "lanes":state.lanes.iter().map(|lane| {
            json!({"repo":lane.key.repo,"branch":lane.key.branch,
                "trial":lane.trial.as_ref().map(|i| json!({"path":i.cwd,"deliveries":i.entries.iter()
                    .map(|e| format!("{} by {}", e.change_id, e.worker)).collect::<Vec<_>>()}))})
        }).collect::<Vec<_>>()})
    }

    /// K: its assignments (the active one, then its queue) with answers, and its peers.
    fn nmk_worker_view(&self, index: usize, worker: &str) -> Value {
        let state = &self.slots[index].data.nmk;
        let manager = &state.workers[worker].manager;
        let active = state.active_assignment(worker);
        let assignments: BTreeMap<_, _> = state
            .changes
            .iter()
            .filter(|(_, c)| c.workers.contains(worker) && c.open())
            .map(|(id, c)| {
                let plan = c.plan_round();
                let answers: Vec<_> = state
                    .manager_questions
                    .iter()
                    .filter(|(_, q)| q.worker == worker && q.change_id == *id && q.plan == plan)
                    .map(|(qid, q)| json!({"id":qid,"question":q.question,"answer":q.answer}))
                    .chain(
                        state
                            .decisions
                            .iter()
                            .filter(|(_, d)| d.worker.as_deref() == Some(worker) && d.change_id == *id && d.worker_plan == Some(plan))
                            .map(|(did, d)| json!({"id":did,"question":d.question,"answer":d.answer})),
                    )
                    .collect();
                // The spec of the plan this K was dispatched on (O-54).
                let dispatched = c.dispatch_rounds.get(worker).copied().unwrap_or(0);
                let spec = self.nmk_plan_spec_json(index, c, dispatched);
                (id, json!({"plan":plan,"current":c.worker_has_open_assignment(worker),
                    "active":active == Some(id.as_str()),
                    "kind":c.kind,"source_n":c.source_n,
                    "node":self.nmk_worker_node_json(index, c.target(), &spec),"spec":spec,
                    "amendments":c.amendments,
                    "instructions":c.instructions.get(worker).unwrap_or(&c.text),
                    "result":c.results.get(worker),
                    "merge":c.merges.get(worker),"answers":answers,
                    "held":state.blocking_change(c, worker)}))
            })
            .collect();
        let peers: BTreeMap<_, _> = state
            .workers
            .iter()
            .filter(|(id, k)| k.manager == *manager && *id != worker && !k.parked)
            .map(|(id, k)| {
                let working: Vec<_> = state
                    .changes
                    .iter()
                    .filter(|(_, c)| c.worker_has_open_assignment(id))
                    .map(|(cid, _)| cid)
                    .collect();
                (id, json!({"label":k.label,"working_on":working}))
            })
            .collect();
        json!({"role":"k","manager":manager,"assignments":assignments,"peers":peers,
            "active":active,"queued":state.queued_assignments(worker),
            "worktree":state.worktrees.get(worker).map(|t| &t.path)})
    }

    /// Open decisions addressed to N `n`, e.g. "n-i-export" with M's question d22 ->
    /// {"d22": {kind: "question", question: "导出空列表时…", from: "m1"}}; one the N made wait
    /// (`depend … --decision`) also says for what while it waits, e.g. d40 -> {…, waiting: "d40
    /// 等 d46 答复", waits_for: [{decision: "d46"}]}.
    fn nmk_pending_decisions<'a>(
        state: &'a crate::nmk_model::NmkState,
        n: &str,
    ) -> BTreeMap<&'a String, Value> {
        state
            .decisions
            .iter()
            .filter(|(_, d)| d.answerer == n && state.decision_pending(d))
            .map(|(id, d)| {
                let mut entry = json!({"kind":d.kind,"change_id":d.change_id,"question":d.question,"from":d.asked_by()});
                if !crate::nmk_block::left(&d.waits_for, state).is_empty() {
                    entry["waiting"] =
                        json!(format!("{id} {}", crate::nmk_block::wait_line(&d.waits_for, state)));
                    entry["waits_for"] = json!(d.waits_for);
                }
                (id, entry)
            })
            .collect()
    }

    /// Everything in N `n`'s inbox, with when each started to wait (`since`, Unix ms, and
    /// `waited`); its questions to the user are in it too. Example: gsdv's held landing ->
    /// [{kind: "hold", id: "7313", change: "c5", description: "c5 合入被挡：…", since:
    /// 1765400613000, waited: "waited 3 min"}]; a hold waiting for c2 is not there.
    fn nmk_inbox(&self, index: usize, n: &str) -> Vec<Value> {
        let state = &self.slots[index].data.nmk;
        let nodes = self.nmk_requirements(index);
        let now = crate::file_sink::now_ms();
        let english = crate::data::AppLanguage::English;
        crate::nmk_replies::inbox_of(state, n)
            .iter()
            .map(|item| {
                json!({"kind":item.kind(),"id":item.id(),"change":item.change(),
                    "description":item.description(state, nodes),
                    "since":item.since(),
                    "waited":item.since().map(|since| crate::nmk_replies::waited_text(english, since, now))})
            })
            .collect()
    }

    /// N (the workspace N or an intent's N): its changes with review rounds, each with its M
    /// and intent (or where it waits for an intent, `held`), open decisions, its inbox, the
    /// progress of the intent lines (what the user sees: it answers 「怎么还没好」 from there)
    /// and the documents it owns; the workspace N also the repositories, coordination nodes and
    /// every M with its intent lines. `gsdv spec graph` shows the whole graph.
    fn nmk_n_view(&self, index: usize, n: &str) -> Value {
        use crate::data::WorkflowAgentTargetKind as Kind;
        let state = &self.slots[index].data.nmk;
        let changes: BTreeMap<_, _> = state
            .changes
            .iter()
            .filter(|(_, c)| c.source_n == n)
            .map(|(id, c)| {
                // Each change names its M (null while it waits for an intent) and its intent.
                let held = c.blocks.iter().find_map(|block| match &block.action {
                    crate::nmk_block::BlockedAction::Route { anchor, n } => {
                        Some(json!({"anchor":anchor,"n":n}))
                    }
                    _ => None,
                });
                let manager = (!c.manager.is_empty()).then_some(&c.manager);
                (
                    id,
                    json!({"kind":c.kind,"plan":c.plan_round(),"node":c.target(),"text":c.text,
                    "manager":manager,"intent":c.intent,"held":held,
                    "reviews":c.reviews,"pending_review":c.pending_review().map(|r| r.round),
                    "cancelled":c.cancelled}),
                )
            })
            .collect();
        // The documents it owns, e.g. an intent's project, tasks and steps in every repository.
        let nodes: Vec<Value> = self
            .nmk_requirements(index)
            .iter()
            .filter(|node| matches!(node.kind, Kind::Repo | Kind::Project | Kind::Task | Kind::Step))
            .filter(|node| self.nmk_owner(index, node) == n)
            .map(|node| json!({"id":node.id,"spec_id":node.spec_id,"kind":node.kind,"path":node.path,"completed":node.completed}))
            .collect();
        let progress = crate::nmk_progress::lines(
            state,
            self.nmk_requirements(index),
            crate::file_sink::now_ms(),
        );
        let mut view = json!({"role":"n","changes":changes,
            "pending_decisions":Self::nmk_pending_decisions(state, n),
            "inbox":self.nmk_inbox(index, n),"progress":progress,"stalls":state.stalls,
            "nodes":nodes});
        if let Some(intent) = crate::nmk_model::n_intent(n) {
            view["intent"] = json!(intent);
            view["manager"] = json!(state.intents.get(intent));
        } else {
            let facts = self.nmk_facts(index);
            let summary =
                super::super::coord::Index::new(state, self.nmk_requirements(index), &facts.graph)
                    .summary(&facts);
            view["scope"] = json!(crate::nmk_model::WORKSPACE_SCOPE);
            view["managers"] = json!(state.managers);
            view["intents"] = json!(state.intents);
            view["workspace"] = json!(summary);
        }
        view["graph"] =
            json!("run `\"${GSDV_BIN:-gsdv}\" spec graph` for every node and reference");
        view
    }

    /// Open decisions addressed to N `n` (O-45), as M and K read them beside a change of that
    /// N, e.g. "n-i-export" with d28 to the user -> {"d28": {kind: "user", to: "n-i-export", …}}.
    fn nmk_decisions_of(&self, index: usize, n: &str) -> BTreeMap<String, Value> {
        let state = &self.slots[index].data.nmk;
        state
            .decisions
            .iter()
            .filter(|(_, d)| d.answerer == n && state.decision_pending(d))
            .map(|(id, d)| {
                (
                    id.clone(),
                    json!({"kind":d.kind,"from":d.asked_by(),"to":d.answerer,
                        "change_id":d.change_id,"question":d.question}),
                )
            })
            .collect()
    }
}
