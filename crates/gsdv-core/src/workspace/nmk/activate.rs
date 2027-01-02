//! The user begins a document or leaves it alone, said to an N or main dialogue (`activate`,
//! `deactivate`) or picked in the menu of its row. What the ledger keeps and means is in
//! [`crate::nmk_ledger::Ledger::active`]; here its M is told, and what was in progress stops or
//! goes on.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{MailKind, Reach, at_or_below};
use serde_json::json;
use std::collections::BTreeSet;

/// What came of beginning a document or leaving it alone.
#[derive(Debug, Default)]
pub(super) struct Activated {
    /// It was all begun before and its M has it: only who dispatched it is new.
    pub again: bool,
    /// Each M that got a mail and how many steps it lists, e.g. [("m1", 2)].
    pub handed: Vec<(String, usize)>,
    /// What to ask the user now about steps without an M.
    pub hints: Vec<String>,
    /// Its open changes that stopped, e.g. ["c1"].
    pub halted: Vec<String>,
    /// Its steps that wait for a case, in words, e.g. ["「重试」还没有验收 case"].
    pub no_case: Vec<String>,
}

impl WorkspaceRuntime {
    /// Begin `node` with everything under it, or leave it alone. `editor` is the agent the user
    /// said it to: it dispatches the work, its one M takes a step nobody owns, and it asks about the
    /// rest; without one gsdv asks in 待确认. What was begun already with an M is only dispatched by
    /// `editor` now: the M has the steps and gets no mail. Steps without an acceptance case stay
    /// idle; when that is all there is to do, or the repository has no branch yet, it is refused and nothing
    /// changes. Example:
    /// ("shop#p1/t1", true, "n1") owned by m1 with two steps to do -> one mail to m1,
    /// {handed: [("m1", 2)]}; (…, false, …) with c1 open -> {halted: ["c1"]}.
    pub(super) fn nmk_set_active(
        &mut self,
        index: usize,
        node: &str,
        on: bool,
        editor: Option<&str>,
    ) -> Result<Activated, String> {
        let at = crate::file_sink::now_ms();
        let path = self.slots[index].data.path.clone();
        let mut done = Activated::default();
        if on {
            let (ledger, docs) = self.nmk_ledger_and_docs(index)?;
            done.no_case = ledger.without_case(node, docs)?;
            let repo = self.nmk_spec_node(index, node).map(|one| one.repo.clone());
            if let Some(repo) = repo {
                self.nmk_spec_branch(index, &repo)?;
            }
        }
        let ledger = self.nmk_ledger_mut(index)?;
        done.again = on && ledger.all_active(node) && ledger.owner_of(node).is_some();
        ledger.set_active(node, on);
        if let Some(by) = editor.filter(|_| on) {
            // Sent out by an agent of it, a document nobody had is its NS's.
            if let Some(ns) = ledger.agents.get(by).map(|agent| agent.ns.clone()) {
                ledger.claim(node, &ns);
            }
            ledger.dispatch(node, by, Reach::All, at);
        }
        if on
            && ledger.owner_of(node).is_none()
            && let Some(m) = editor
                .and_then(|editor| ledger.route(node, editor))
                .map(str::to_owned)
        {
            ledger
                .assign(node, &m, at)
                .map_err(|error| error.to_string())?;
        }
        nmk_journal::record(
            &path,
            NmkEvent::Active,
            json!({"node": node, "active": on, "by": editor.unwrap_or("user")}),
        );
        if on {
            let ms: BTreeSet<String> = {
                let (ledger, docs) = self.nmk_ledger_and_docs(index)?;
                let steps = docs.iter().filter(|step| {
                    step.kind == Kind::Step && !step.completed && at_or_below(&step.spec_id, node)
                });
                steps
                    .filter_map(|step| ledger.owner_of(&step.spec_id).map(str::to_owned))
                    .collect()
            };
            for m in ms.into_iter().filter(|_| !done.again) {
                let lead = format!("用户说 {node} 开始做");
                let listed = self.nmk_send_steps(index, node, &m, &lead, at)?;
                if listed > 0 {
                    done.handed.push((m, listed));
                }
            }
            let (ledger, docs) = self.nmk_ledger_and_docs(index)?;
            let nodes = [node.to_owned()];
            match editor {
                Some(_) => {
                    let without = ledger.without_m(&nodes, docs);
                    done.hints = without.iter().map(|one| one.hint()).collect();
                }
                None => ledger.ask_which_m(&nodes, docs, at),
            }
        }
        if let Some(editor) = editor.filter(|_| on && !done.again) {
            done.hints
                .extend(self.nmk_joint_hint(index, node, editor, at));
        }
        done.halted = self.nmk_follow_active(index);
        self.nmk_release_waits(index);
        self.nmk_run_merge(index);
        self.mark_render_dirty();
        Ok(done)
    }

    /// Stop the open changes of documents that are inactive and let the others go on; returns those
    /// that stopped now. Runs after every change of the ledger, so a ledger of an older gsdv (every
    /// document inactive) comes in line the same way. Example: c1's step left alone -> ["c1"].
    pub(super) fn nmk_follow_active(&mut self, index: usize) -> Vec<String> {
        if !self
            .nmk_ledger(index)
            .is_ok_and(|ledger| ledger.active_differs())
        {
            return Vec::new();
        }
        let path = self.slots[index].data.path.clone();
        let running: Vec<String> = self.slots[index]
            .nmk
            .iter()
            .flat_map(|view| view.live.keys().cloned())
            .collect();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return Vec::new();
        };
        let halted = ledger.follow_active(&running, crate::file_sink::now_ms());
        for one in &halted {
            nmk_journal::record(
                &path,
                NmkEvent::Active,
                json!({"change": one.change, "active": false, "withdrawn": one.withdrawn}),
            );
        }
        halted.into_iter().map(|one| one.change).collect()
    }

    /// One mail to M `m` with the steps that may be worked on under `node` that are its own and still to do: not
    /// ticked, not of a more specific M, no open change of another M. Returns how many it lists;
    /// none -> no mail. An M not running starts for its mail as usual. Example: ("shop#p1", "m2",
    /// "shop#p1 归你了") with a1 stopped as c4, a2 ticked, a3 of m1 -> 1, "shop#p1 归你了，下面 1 个
    /// step 还没完成：\n- shop#p1/t1/a1「导出」（c4 停着，接着做）\n…".
    pub(super) fn nmk_send_steps(
        &mut self,
        index: usize,
        node: &str,
        m: &str,
        lead: &str,
        at: u64,
    ) -> Result<usize, String> {
        let ledger = self.nmk_ledger(index)?;
        let mut paused = false;
        let steps: Vec<String> = self.slots[index]
            .nmk
            .iter()
            .flat_map(|view| &view.requirements)
            .filter(|step| step.kind == Kind::Step && !step.completed)
            .filter(|step| at_or_below(&step.spec_id, node) && ledger.idle(step).is_none())
            .filter(|step| ledger.owner_of(&step.spec_id) == Some(m))
            .filter_map(|step| {
                let open = ledger
                    .changes
                    .iter()
                    .find(|(_, change)| change.is_open() && change.node == step.spec_id);
                let mut title = format!("- {}「{}」", step.spec_id, step.label.trim());
                if let Some(parts) = ledger.joint.get(&step.spec_id) {
                    title.push_str(&format!("（负责联合验收，等 {}）", parts.join("、")));
                }
                match open {
                    None => Some(title),
                    Some((id, change)) if change.m == m => {
                        paused |= change.paused_at.is_some();
                        let state = match change.paused_at {
                            Some(_) => "停着，接着做",
                            None => "在途",
                        };
                        Some(format!("{title}（{id} {state}）"))
                    }
                    Some(_) => None,
                }
            })
            .collect();
        if steps.is_empty() {
            return Ok(0);
        }
        let mut text = format!(
            "{lead}，下面 {} 个 step 还没完成：\n{}\n要做哪个就 `gsdv nmk start NODE`。",
            steps.len(),
            steps.join("\n")
        );
        if paused {
            text.push_str(
                "停着的变更：停的时候文档可能改过，按原样再 `declare` 一次换成最新的文档，再叫醒那个 K。",
            );
        }
        self.nmk_ledger_mut(index)?
            .append_mail(m, None, MailKind::Assigned, &text, at)
            .map_err(|error| error.to_string())?;
        Ok(steps.len())
    }
}
