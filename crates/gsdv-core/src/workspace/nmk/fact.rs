//! `gsdv nmk fact TEXT [--scope …]` in the runtime: which node a standing fact goes into, and
//! the line that reaches every K working below that node once gsdv committed it (no new plan,
//! no amend). Writing the line is the spec job's ([`crate::nmk_fact`] places it).
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{NmkRequirement, WORKSPACE_N};

/// Height of a level in the tree, e.g. Step 0 < Task 1 < Project 2 < Repo 3.
fn rank(kind: Kind) -> u8 {
    match kind {
        Kind::Step => 0,
        Kind::Task => 1,
        Kind::Project => 2,
        Kind::Repo | Kind::Workspace => 3,
    }
}

impl WorkspaceRuntime {
    /// The node a fact of `actor` goes into: `scope` (task | project | repo) at or above the
    /// caller's own node; the workspace N names the node itself.
    /// Example: (step N of s1aaaa, "task") -> its task; (task N, "repo") -> its repository root;
    /// (project N, "task") -> Err; ("n-ws", "shop-api#p1x2") -> that project.
    pub(super) fn nmk_fact_target(
        &self,
        index: usize,
        actor: &str,
        scope: &str,
    ) -> Result<NmkRequirement, String> {
        if actor == WORKSPACE_N {
            // The workspace N has no node to count levels from: it names one.
            if matches!(scope, "task" | "project" | "repo") {
                return Err(
                    "工作区 N 的 fact 要写 --scope 节点（仓库名 | 仓库名#pppp | 仓库名#pppp/tttt）"
                        .into(),
                );
            }
            let node = self.nmk_spec_target(index, scope)?;
            if node.kind == Kind::Step {
                return Err(format!(
                    "{scope} 是 step：常设事实写在 task、project 或仓库"
                ));
            }
            return Ok(node);
        }
        let level = match scope {
            "task" => Kind::Task,
            "project" => Kind::Project,
            "repo" => Kind::Repo,
            other => return Err(format!("--scope {other}: use task, project or repo")),
        };
        let mut current = self
            .nmk_requirement(index, actor)
            .ok_or("only an N records a fact")?;
        loop {
            if current.kind == level {
                return Ok(current.clone());
            }
            if rank(current.kind) > rank(level) {
                return Err(format!(
                    "--scope {scope} is below your node ({}): use a level at or above it",
                    current.spec_id
                ));
            }
            current = current
                .parent
                .as_deref()
                .and_then(|parent| self.nmk_requirement(index, parent))
                .ok_or_else(|| format!("no {scope} above {}", current.spec_id))?;
        }
    }

    /// Tell every K working on an open change at or below `node` (through the tree or the
    /// References of a coordination node) the fact `line` committed by `by`, scoped to the
    /// change's current plan; returns "change→K" for each. The plan does not change.
    /// Example: fact 测试机：lab-b on task t3k4 replacing 测试机：lab-a, c3 with k1 on a step of it
    /// -> k1 reads "[约定更新] 订单导出 · 测试机：lab-b（取代 测试机：lab-a）…", ["c3→k1"].
    pub(super) fn nmk_deliver_fact(
        &mut self,
        index: usize,
        by: &str,
        node: &str,
        line: &str,
        replaced: Option<&str>,
    ) -> Vec<String> {
        let label = self
            .nmk_requirement(index, node)
            .map_or_else(|| node.to_owned(), |node| node.label.clone());
        let instead = replaced
            .filter(|old| *old != line)
            .map(|old| format!("（取代 {old}）"))
            .unwrap_or_default();
        let section = crate::nmk_fact::section(line);
        let state = &self.slots[index].data.nmk;
        let targets: Vec<(String, u64, Vec<String>)> = state
            .changes
            .iter()
            .filter(|(_, change)| change.open())
            .filter(|(_, change)| {
                change.target() == node
                    || self.nmk_upper_nodes(index, change.target()).contains(node)
            })
            .map(|(id, change)| {
                let workers = change
                    .current_workers()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                (id.clone(), change.plan_round(), workers)
            })
            .collect();
        let mut delivered = Vec::new();
        for (change, plan, workers) in targets {
            for worker in workers {
                let text = format!(
                    "[约定更新] {label} · {line}{instead}\n用户定的常设事实，gsdv 已写进「{label}」的 `## {section}`。照此继续 {change}（plan {plan} 不变），不用回复。"
                );
                self.nmk_notify(
                    index,
                    &worker,
                    Some(by),
                    MailEntry::new(Some((&change, plan)), text),
                );
                delivered.push(format!("{change}→{worker}"));
            }
        }
        delivered
    }
}
