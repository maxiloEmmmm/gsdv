//! `gsdv nmk fact TEXT --scope NODE` in the runtime: which node a standing fact goes into (a
//! step, task or project, the narrowest covering it), and the mail on every open change below
//! that node once gsdv committed it (no new plan, no amend), unless a narrower node already
//! states that key for the change's step. Writing the line is the spec job's
//! ([`crate::nmk_fact`] places it).
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_fact::Standing;
use crate::nmk_ledger::{MailKind, doc_parent};
use crate::nmk_model::NmkRequirement;

/// The refusal for `--scope repo`: a repository root holds no standing facts.
const NO_REPO_SCOPE: &str =
    "--scope repo：仓库根不写常设事实；写在覆盖它的最窄一级：step、task 或 project";

impl WorkspaceRuntime {
    /// The node a fact goes into: the step, task or project `scope` names; a repository root
    /// is refused. Example: "shop#p1x2" -> that project; "repo" or "shop" -> Err.
    pub(super) fn nmk_fact_target(
        &self,
        index: usize,
        scope: &str,
    ) -> Result<NmkRequirement, String> {
        if scope == "repo" {
            return Err(NO_REPO_SCOPE.into());
        }
        let node = self.nmk_spec_target(index, scope)?;
        if !matches!(node.kind, Kind::Step | Kind::Task | Kind::Project) {
            return Err(NO_REPO_SCOPE.into());
        }
        Ok(node)
    }

    /// A node's own standing lines as the latest load read them, by graph ID. Example: the
    /// step with `### 测试环境\n- 测试机：lab2` -> {env: ["- 测试机：lab2"]}.
    fn nmk_own_standing(&self, index: usize, spec_id: &str) -> Standing {
        let facts = self.nmk_facts(index);
        facts
            .graph
            .find(spec_id)
            .map(|at| facts.graph.nodes[at].standing.clone())
            .unwrap_or_default()
    }

    /// Mail the fact `line` that `by` committed into `node` (a graph ID) on every open change
    /// at or below it, except a development change on the node itself (the node's own change
    /// mail reaches it) and a change whose narrower node states the same key (that line wins
    /// there). Returns ("change", "change（node：line）" for each skipped by a narrower line).
    /// Example: fact 测试机：lab-b on task t1 replacing 测试机：lab-a, c3 on a step of it -> c3
    /// reads "订单导出 · 测试机：lab-b（取代 测试机：lab-a）…" -> (["c3"], []).
    pub(super) fn nmk_deliver_fact(
        &mut self,
        index: usize,
        by: &str,
        node: &str,
        line: &str,
        replaced: Option<&str>,
    ) -> (Vec<String>, Vec<String>) {
        let label = self
            .nmk_spec_node(index, node)
            .map_or_else(|| node.to_owned(), |found| found.label.clone());
        let instead = replaced
            .filter(|old| *old != line)
            .map(|old| format!("（取代 {old}）"))
            .unwrap_or_default();
        let section = crate::nmk_fact::section(line);
        let wanted = crate::nmk_fact::key(line).map(str::to_owned);
        let targets = self.nmk_fact_changes(index, node);
        let mut told = Vec::new();
        let mut overridden = Vec::new();
        for (change, m, target, plan) in targets {
            // A narrower node between the change's node and `node` stating the key wins there.
            let mut narrower = None;
            let mut at = Some(target.as_str());
            while let (Some(id), Some(wanted)) = (at, wanted.as_deref()) {
                if id == node {
                    break;
                }
                let own = self.nmk_own_standing(index, id);
                if let Some(found) = own
                    .env
                    .iter()
                    .chain(&own.rules)
                    .find(|line| crate::nmk_fact::key(line) == Some(wanted))
                {
                    let found = found.trim().trim_start_matches(['-', '*']).trim_start();
                    narrower = Some(format!("{id}：{found}"));
                    break;
                }
                at = doc_parent(id);
            }
            if let Some(narrower) = narrower {
                overridden.push(format!("{change}（{narrower}）"));
                continue;
            }
            let text = format!(
                "{label} · {line}{instead}\n用户定的常设事实，{by} 已写进「{label}」的 `## {section}`。照此继续 {change}（plan {plan} 不变），不用回复。"
            );
            if self.nmk_mail_fact(index, &m, &change, &text) {
                told.push(change);
            }
        }
        (told, overridden)
    }

    /// Mail on every open change below `node` that its lines with `keys` are gone, and why; returns
    /// the changes. Example: (t1, ["测试机"], "改由 gsdv 排"), c3 on a step of it -> ["c3"].
    pub(super) fn nmk_deliver_dropped(
        &mut self,
        index: usize,
        node: &str,
        keys: &[String],
        why: &str,
    ) -> Vec<String> {
        let label = self
            .nmk_spec_node(index, node)
            .map_or_else(|| node.to_owned(), |found| found.label.clone());
        let keys = keys.join("」「");
        let mut told = Vec::new();
        for (change, m, _, plan) in self.nmk_fact_changes(index, node) {
            let text = format!(
                "{label} · 这几条不再算数，已经删掉：「{keys}」。{why}\n照现在的文档和 `gsdv nmk rules` 继续 {change}（plan {plan} 不变），不用回复。"
            );
            if self.nmk_mail_fact(index, &m, &change, &text) {
                told.push(change);
            }
        }
        told
    }

    /// The open changes a fact on `node` holds for: (change, its M, its node, its plan). Those on
    /// `node` itself are left out: the mail of the document change reaches them.
    /// Example: c3 on shop#p1/t1/s1, node shop#p1/t1 -> [("c3", "m1", "shop#p1/t1/s1", 0)].
    fn nmk_fact_changes(&self, index: usize, node: &str) -> Vec<(String, String, String, u64)> {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return Vec::new();
        };
        ledger
            .changes
            .iter()
            .filter(|(_, change)| change.is_open() && change.paused_at.is_none())
            .filter(|(_, change)| crate::nmk_ledger::at_or_below(&change.node, node))
            .filter(|(_, change)| change.node != node)
            .map(|(id, change)| {
                let plan = change.plan_round();
                (id.clone(), change.m.clone(), change.node.clone(), plan)
            })
            .collect()
    }

    /// Mail `text` about a fact to `m` on `change`; false (logged): the ledger took none.
    /// Example: (m1, c3, "订单导出 · 测试机：lab-b…") -> true.
    fn nmk_mail_fact(&mut self, index: usize, m: &str, change: &str, text: &str) -> bool {
        let at = crate::file_sink::now_ms();
        let sent = self.nmk_ledger_mut(index).and_then(|ledger| {
            ledger
                .append_mail(m, Some(change), MailKind::Fact, text, at)
                .map_err(|error| error.to_string())
        });
        if let Err(error) = &sent {
            log::warn!("NMK could not mail the fact to {change}: {error}");
        }
        sent.is_ok()
    }
}
