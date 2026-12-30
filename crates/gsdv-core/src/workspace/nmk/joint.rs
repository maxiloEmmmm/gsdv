//! Joint acceptance in the runtime: which step puts the parts of a feature together
//! ([`crate::nmk_ledger::Ledger::set_joint`]), its K held at `result` until the others landed, and the
//! mail that lets it go on. What is still missing is looked up each time; the change only keeps that
//! its K waits ([`crate::nmk_ledger::JointWait`]), written here alone.
use super::*;
use crate::nmk_block::{BlockedAction, Blocks, PREREQ_PREFIX};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::{Dispatch, JointWait, MailKind, MergeStatus, at_or_below};
use serde_json::json;
use std::collections::BTreeSet;

/// Steps begun one by one within this time count as begun together, for the reminder.
const TOGETHER_MS: u64 = 120_000;

/// What came of saying who does the joint acceptance.
#[derive(Debug, Default)]
pub(super) struct JointSet {
    /// The step, e.g. "web#p1/t1/a1".
    pub step: String,
    /// The steps it waits for, e.g. ["api#p1/t1/b2"]; none: it no longer does it.
    pub parts: Vec<String>,
    /// The M that was told; None when it has none or the step is not begun.
    pub told: Option<String>,
    /// It has no case of the joint acceptance yet.
    pub no_case: bool,
}

impl WorkspaceRuntime {
    /// Say that `step` tries the parts of a feature together and waits for `parts`, or (none) that it
    /// no longer does; it counts at once, also for work under way. `by` is the main dialogue or N the
    /// user said it to. The M of a begun step is told. Example: ("web#a1", ["api#b2"], "n3") with c4 of
    /// m1 on it -> {told: "m1"}, one mail on c4.
    pub(super) fn nmk_set_joint(
        &mut self,
        index: usize,
        step: &str,
        parts: &[String],
        by: &str,
    ) -> Result<JointSet, String> {
        let known = |rt: &Self, text: &str| rt.nmk_spec_target(index, text).map(|doc| doc.spec_id);
        let step = match known(self, step) {
            Ok(id) => id,
            // A record whose document is not read now can still be taken away.
            Err(error) => {
                match self.nmk_ledger(index)?.joint.contains_key(step) && parts.is_empty() {
                    true => step.to_owned(),
                    false => return Err(error),
                }
            }
        };
        let parts = parts
            .iter()
            .map(|part| known(self, part))
            .collect::<Result<Vec<String>, String>>()?;
        let graph = self.nmk_facts(index).graph;
        let before = |step: &str| prerequisite_steps(&graph, step);
        let (ledger, docs) = self.nmk_ledger_and_docs(index)?;
        if parts.is_empty() && !ledger.joint.contains_key(&step) {
            return Err(format!("{step} 本来就不负责联合验收"));
        }
        ledger.set_joint(&step, parts, docs, before)?;
        let parts = ledger.joint.get(&step).cloned().unwrap_or_default();
        let doc = docs.iter().find(|doc| doc.spec_id == step);
        let no_case = !parts.is_empty() && doc.is_some_and(|doc| !doc.joint_case);
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Joint,
            json!({"node": step, "waits": parts, "by": by}),
        );
        let told = self.nmk_tell_joint(index, &step, &parts, &format!("{by} 改了联合验收"));
        self.nmk_release_joint(index);
        self.nmk_retry_prerequisites(index);
        self.nmk_run_merge(index);
        self.mark_render_dirty();
        Ok(JointSet {
            step,
            parts,
            told,
            no_case,
        })
    }

    /// Mail the M of a begun `step` what it waits for now, on its open change when it has one; returns
    /// that M. Example: a1 of m1 waiting for [b2], "n3 改了联合验收" -> "n3 改了联合验收：web#…/a1「页面」
    /// 负责联合验收，等 api#…/b2「接口」合入后才能交付" to m1.
    fn nmk_tell_joint(
        &mut self,
        index: usize,
        step: &str,
        parts: &[String],
        lead: &str,
    ) -> Option<String> {
        let name = self.nmk_step_name(index, step);
        let text = match parts.is_empty() {
            true => format!("{lead}：{name} 不再负责联合验收，做完就交付，不等别的 step"),
            false => {
                let parts: Vec<String> = parts
                    .iter()
                    .map(|part| self.nmk_step_name(index, part))
                    .collect();
                format!(
                    "{lead}：{name} 负责联合验收，等 {} 合入后才能交付；开发不用等",
                    parts.join("、")
                )
            }
        };
        let ledger = self.nmk_ledger_mut(index).ok()?;
        if !ledger.active(step) {
            return None;
        }
        let open = ledger
            .changes
            .iter()
            .find(|(_, change)| change.is_open() && change.node == step);
        let (m, change) = match open {
            Some((id, change)) => (change.m.clone(), Some(id.clone())),
            None => (ledger.owner_of(step)?.to_owned(), None),
        };
        let at = crate::file_sink::now_ms();
        let sent = ledger.append_mail(&m, change.as_deref(), MailKind::DocChange, &text, at);
        match sent {
            Ok(_) => Some(m),
            Err(error) => {
                log::warn!("NMK could not tell {m} about the joint acceptance: {error}");
                None
            }
        }
    }

    /// A step with its title, e.g. "web#p1/t1/a1" -> "web#p1/t1/a1「页面」"; not loaded -> its ID.
    pub(super) fn nmk_step_name(&self, index: usize, step: &str) -> String {
        match self.nmk_spec_node(index, step) {
            Some(doc) => format!("{step}「{}」", doc.title()),
            None => step.to_owned(),
        }
    }

    /// The steps the step of `change` still waits for ([`crate::nmk_ledger::Ledger::joint_left`]).
    pub(super) fn nmk_joint_left(&self, index: usize, change: &str) -> Vec<String> {
        let docs = self.slots[index]
            .nmk
            .as_ref()
            .map(|view| &view.requirements);
        let Ok(ledger) = self.nmk_ledger(index) else {
            return Vec::new();
        };
        let change = ledger.changes.get(change);
        change.map_or_else(Vec::new, |change| {
            ledger.joint_left(&change.node, docs.map_or(&[], |docs| docs.as_slice()))
        })
    }

    /// Hold the K of `change` while its step waits for others, and say for what; None when it waits
    /// for nothing, or its change takes no more work anyway. Example: c4 on a1, b2 not landed ->
    /// Some("c4 负责联合验收，还在等 api#…/b2「接口」：…"), c4 shown as waiting.
    pub(super) fn nmk_hold_joint(&mut self, index: usize, change: &str) -> Option<String> {
        self.nmk_ledger(index).ok()?.refuse_settled(change).ok()?;
        let left = self.nmk_joint_left(index, change);
        if left.is_empty() {
            return None;
        }
        let names: Vec<String> = left
            .iter()
            .map(|step| self.nmk_step_name(index, step))
            .collect();
        let path = self.slots[index].data.path.clone();
        let record = self.nmk_ledger_mut(index).ok()?.changes.get_mut(change)?;
        let since = record.joint_wait.as_ref().map(|wait| wait.since);
        if since.is_none() {
            nmk_journal::record(
                &path,
                NmkEvent::Block,
                json!({"change": change, "action": "joint", "waits_for": left}),
            );
        }
        record.joint_wait = Some(JointWait {
            since: since.unwrap_or_else(crate::file_sink::now_ms),
            left,
        });
        self.mark_render_dirty();
        Some(format!(
            "{change} 负责联合验收，还在等 {}：都合入后 gsdv 在 {change} 上给你一封信，再把各部分合入后的版本装到一起跑联合验收，和自己的 case 一次交付。自己的 case 没验完就先验；没别的可做就还掉测试机，告诉 M 后停下",
            names.join("、")
        ))
    }

    /// Send an accepted joint acceptance back when a part landed again since it was tried, or is waited
    /// for only since; true when it was. Its K tries all parts together once more. Example: c140 tried
    /// with b2 at c130, c135 landed on b2 since -> round returned, "[退回] c140 …：api#…/b2「接口」c130 →
    /// c135 …" on c140; nothing new -> false.
    pub(super) fn nmk_return_joint(&mut self, index: usize, change: &str) -> bool {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return false;
        };
        let moved = ledger.joint_moved(change);
        if moved.is_empty() {
            return false;
        }
        let words: Vec<String> = moved
            .iter()
            .map(|one| {
                let name = self.nmk_step_name(index, &one.step);
                let now = one.now.as_deref().unwrap_or("直接勾选，没有变更");
                match &one.tried {
                    None => format!("{name} 是交付以后才加进来的（现在是 {now}）"),
                    Some(Some(before)) => format!("{name} 从 {before} 换成了 {now}"),
                    Some(None) => format!("{name} 又合入了 {now}"),
                }
            })
            .collect();
        let feedback = format!(
            "交付以后，一起验的部分变了：{}。把各部分现在合入的版本和你的分支重新装到同一处，只需重跑联合验收的 case，不许用模拟数据；自己的 case 没受影响就沿用原来的证据（命令和证据文件见 `change {change}`），再一次 result 交齐。",
            words.join("；")
        );
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return false;
        };
        let Some(round) = ledger.return_round(change, &feedback, MergeStatus::Withdrawn) else {
            return false;
        };
        let steps: Vec<_> = moved
            .iter()
            .map(|one| json!({"node": one.step, "tried": one.tried, "now": one.now}))
            .collect();
        nmk_journal::record(
            &path,
            NmkEvent::Merge,
            json!({"change": change, "outcome": "joint_moved", "round": round, "moved": steps}),
        );
        self.nmk_after_return(index, change, round, &feedback, "gsdv");
        true
    }

    /// Look again at accepted changes whose landing waits for the parts of their joint acceptance: a
    /// part whose rework was cancelled is done again without any document changing. Example: c140 held
    /// for b2, c135 on b2 cancelled -> c140 lands.
    fn nmk_release_joint_landings(&mut self, index: usize) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let held = |id: &&String| {
            let change = ledger.changes.get(*id);
            change.is_some_and(|change| {
                let block = change.blocks.held(&BlockedAction::Land);
                ledger.joint.contains_key(&change.node)
                    && block.is_some_and(|block| block.reason.starts_with(PREREQ_PREFIX))
            })
        };
        let free: Vec<String> = ledger
            .land_queue
            .iter()
            .filter(held)
            .filter(|id| self.nmk_prereq_reason(index, id).is_none())
            .cloned()
            .collect();
        for id in &free {
            self.nmk_unhold(index, id, &BlockedAction::Land);
        }
        if !free.is_empty() {
            self.nmk_run_merge(index);
        }
    }

    /// Look again at every change whose K waits for the other steps: with all of them done one mail
    /// on it lets the K go on, else what is left is kept current. Nothing before the documents are
    /// loaded: what is ticked is not known yet. Example: c4 waits for b2 and c3, b2 lands -> left [c3];
    /// c3 lands -> "[等待结束] c4：…" on c4.
    pub(super) fn nmk_release_joint(&mut self, index: usize) {
        let loaded = self.slots[index]
            .nmk
            .as_ref()
            .is_some_and(|view| view.facts.loaded);
        if loaded {
            self.nmk_release_joint_landings(index);
        }
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let waiting: Vec<(String, Vec<String>)> = ledger
            .changes
            .iter()
            .filter(|(_, change)| loaded && change.is_open() && ledger.active(&change.node))
            .filter_map(|(id, change)| Some((id.clone(), change.joint_wait.as_ref()?.left.clone())))
            .collect();
        for (id, before) in waiting {
            let left = self.nmk_joint_left(index, &id);
            if left == before {
                continue;
            }
            let done: Vec<String> = before
                .iter()
                .filter(|step| !left.contains(step))
                .map(|step| self.nmk_step_name(index, step))
                .collect();
            let path = self.slots[index].data.path.clone();
            let Ok(ledger) = self.nmk_ledger_mut(index) else {
                return;
            };
            let Some(record) = ledger.changes.get_mut(&id) else {
                continue;
            };
            if !left.is_empty() {
                if let Some(wait) = &mut record.joint_wait {
                    wait.left = left;
                }
                continue;
            }
            record.joint_wait = None;
            let m = record.m.clone();
            let still = ledger.joint.contains_key(&ledger.changes[&id].node);
            let then = match still {
                true => format!(
                    "{} 都合入了。把各部分合入后的版本和你的分支装到同一处，跑联合验收的 case，不许用模拟数据，和自己的 case 一次交付",
                    done.join("、")
                ),
                false => "它不再负责联合验收，验完自己的 case 就交付".to_owned(),
            };
            let who = ledger.worker(&id).to_owned();
            let text = format!(
                "[等待结束] {id}：{who} 等的都已完成：{then}。接着做 {id}，先 `inbox` 看全文。"
            );
            let at = crate::file_sink::now_ms();
            if let Err(error) =
                ledger.append_mail(&m, Some(&id), MailKind::DependencyMet, &text, at)
            {
                log::warn!("NMK could not mail the end of {id}'s wait: {error}");
            }
            nmk_journal::record(
                &path,
                NmkEvent::Continue,
                json!({"change": id, "action": "joint", "by": "gsdv", "why": then}),
            );
            self.mark_render_dirty();
        }
    }

    /// `node` is gone from the documents: the joint acceptances that named it go on without it, and
    /// their M hear of it. Example: b2 dropped while a1 waits for b2 -> a1 waits for nothing, one mail.
    pub(super) fn nmk_forget_joint(&mut self, index: usize, node: &str) {
        let named = |ledger: &crate::nmk_ledger::Ledger| {
            ledger.joint.iter().any(|(step, parts)| {
                at_or_below(step, node) || parts.iter().any(|part| at_or_below(part, node))
            })
        };
        if !self.nmk_ledger(index).is_ok_and(named) {
            return;
        }
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        for (step, parts) in ledger.forget_joint(node) {
            nmk_journal::record(
                &self.slots[index].data.path,
                NmkEvent::Joint,
                json!({"node": step, "waits": parts, "by": "gsdv"}),
            );
            self.nmk_tell_joint(index, &step, &parts, &format!("{node} 从文档里删了"));
        }
        self.nmk_release_joint(index);
    }

    /// What to remind `editor` of after it began `node`: that steps begun together, none of them in a
    /// joint acceptance, may be one feature. Once for each lot, also when they were begun one by one.
    /// Example: task t1 with two such steps -> Some("一起开始了 2 个 step…"); one step alone, or steps
    /// one of which has it -> None.
    pub(super) fn nmk_joint_hint(
        &self,
        index: usize,
        node: &str,
        editor: &str,
        at: u64,
    ) -> Option<String> {
        let ledger = self.nmk_ledger(index).ok()?;
        let docs = &self.slots[index].nmk.as_ref()?.requirements;
        let begun = |id: &str, one: &Dispatch| {
            one.by == editor && at.saturating_sub(one.at) < TOGETHER_MS && !at_or_below(id, node)
        };
        let lately: Vec<&String> = ledger
            .dispatched
            .iter()
            .filter(|(id, one)| one.all.as_ref().is_some_and(|one| begun(id, one)))
            .map(|(id, _)| id)
            .collect();
        let steps = |tops: &[&String]| -> BTreeSet<String> {
            docs.iter()
                .filter(|doc| doc.kind == crate::data::WorkflowAgentTargetKind::Step)
                .filter(|doc| !doc.completed && ledger.active(&doc.spec_id))
                .filter(|doc| tops.iter().any(|top| at_or_below(&doc.spec_id, top)))
                .map(|doc| doc.spec_id.clone())
                .collect()
        };
        let node = node.to_owned();
        let new = steps(&[&node]);
        let before = steps(&lately);
        let before = before.difference(&new).count();
        let count = before + new.len();
        let known = ledger
            .joint
            .iter()
            .any(|(step, parts)| new.contains(step) || parts.iter().any(|part| new.contains(part)));
        (count >= 2 && before < 2 && !known).then(|| {
            format!(
                "一起开始了 {count} 个 step，都没说谁负责联合验收：如果是同一个功能，跟用户说一句由哪个来，再 `joint STEP --wait STEP…`；互不相干就不用管"
            )
        })
    }
}

/// The steps `step` waits for by the 前置 of its document or a document above it. A task or project
/// waited for stands for every step under it and in what it references. Example: a1 after part
/// api#t1 with steps b1 and b2 -> [b1, b2]; none -> [].
fn prerequisite_steps(graph: &crate::spec_graph::Graph, step: &str) -> Vec<String> {
    let Some(at) = graph.find(step) else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    let mut open: Vec<usize> = graph.waits(at).iter().map(|wait| wait.from).collect();
    let mut steps = Vec::new();
    while let Some(at) = open.pop() {
        if !seen.insert(at) {
            continue;
        }
        if graph.nodes[at].kind == crate::spec_graph::NodeKind::Step {
            steps.push(graph.nodes[at].id.clone());
        }
        open.extend(graph.children(at).iter().chain(graph.parts(at)));
    }
    steps
}
