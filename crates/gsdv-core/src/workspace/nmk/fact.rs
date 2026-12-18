//! `gsdv nmk fact TEXT [--scope …]` in the runtime: which node a standing fact goes into (a
//! step, task or project: the narrowest covering it, by default the N's own node), the facts
//! that hold for a node (its own lines with those above it, a narrower key winning), and the
//! line that reaches every K working below the node once gsdv committed it (no new plan, no
//! amend) unless a narrower node already states that key for the K's step. Writing the line is
//! the spec job's ([`crate::nmk_fact`] places it).
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_fact::Standing;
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

/// The refusal for `--scope repo`: a repository root holds no standing facts.
const NO_REPO_SCOPE: &str =
    "--scope repo：仓库根不写常设事实；写在覆盖它的最窄一级：step、task 或 project";

impl WorkspaceRuntime {
    /// The node a fact of `actor` goes into. `scope` "" is the caller's own node; step | task |
    /// project is that level at or above it; the workspace N and a repository N (no level of
    /// their own to write) name a step, task or project node; a repository root is refused.
    /// Example: (step N of s1aaaa, "") -> that step; (step N, "task") -> its task; (task N,
    /// "step") -> Err; (any N, "repo") -> Err; ("n-ws", "shop-api#p1x2") -> that project.
    pub(super) fn nmk_fact_target(
        &self,
        index: usize,
        actor: &str,
        scope: &str,
    ) -> Result<NmkRequirement, String> {
        if scope == "repo" {
            return Err(NO_REPO_SCOPE.into());
        }
        let level = match scope {
            "" => None,
            "step" => Some(Kind::Step),
            "task" => Some(Kind::Task),
            "project" => Some(Kind::Project),
            _ => {
                // A named node: only for an N that has no level of its own to start from.
                let own_repo = self
                    .nmk_requirement(index, actor)
                    .filter(|own| own.kind == Kind::Repo);
                if actor != WORKSPACE_N && own_repo.is_none() {
                    return Err(format!("--scope {scope}: use step, task or project"));
                }
                let node = self.nmk_spec_target(index, scope)?;
                if node.kind == Kind::Repo {
                    return Err(NO_REPO_SCOPE.into());
                }
                if let Some(own) = own_repo
                    && node.repo != own.repo
                {
                    return Err(format!("{scope} 不在你的仓库里"));
                }
                return Ok(node);
            }
        };
        if actor == WORKSPACE_N {
            return Err(
                "工作区 N 的 fact 要写 --scope 节点（仓库名#pppp | 仓库名#pppp/tttt | 仓库名#ssssss）"
                    .into(),
            );
        }
        let mut current = self
            .nmk_requirement(index, actor)
            .ok_or("only an N records a fact")?;
        let Some(level) = level else {
            if current.kind == Kind::Repo {
                return Err(
                    "仓库 N 的 fact 要写 --scope 节点（仓库名#pppp | 仓库名#pppp/tttt | 仓库名#ssssss）：仓库根不写常设事实"
                        .into(),
                );
            }
            return Ok(current.clone());
        };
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

    /// The nodes whose standing lines hold for `node`, narrowest first: itself, its tree
    /// parents up to the repository, then the coordination nodes above it.
    /// Example: step s1 of task t1 in project p1, listed by coordination task c9 -> [s1, t1, p1,
    /// repo, c9, …].
    pub(super) fn nmk_fact_chain(&self, index: usize, node: &str) -> Vec<String> {
        let mut chain = vec![node.to_owned()];
        let mut current = self.nmk_requirement(index, node);
        while let Some(parent) = current.and_then(|n| n.parent.clone()) {
            current = self.nmk_requirement(index, &parent);
            chain.push(parent);
        }
        for (above, _) in self.nmk_upper_walk(index, node) {
            if !chain.contains(&above) {
                chain.push(above);
            }
        }
        chain
    }

    /// A node's own standing lines as the latest load read them (a repository root's are the
    /// older documents' only). Example: the step with `### 测试环境\n- 测试机：lab2` -> {env:
    /// ["- 测试机：lab2"]}.
    fn nmk_own_standing(&self, index: usize, node: &str) -> Standing {
        let Some(node) = self.nmk_requirement(index, node) else {
            return Standing::default();
        };
        let facts = self.nmk_facts(index);
        if node.kind == Kind::Repo {
            return facts
                .graph
                .repo_standing
                .get(&node.repo)
                .cloned()
                .unwrap_or_default();
        }
        facts
            .graph
            .find(&node.spec_id)
            .map(|at| facts.graph.nodes[at].standing.clone())
            .unwrap_or_default()
    }

    /// The standing facts that hold for work on `node`: its chain's lines, a narrower key
    /// winning ([`Standing::effective`]). Example: step 测试机：lab2 under project 测试机：lab1
    /// -> env ["- 测试机：lab2"].
    pub(super) fn nmk_standing(&self, index: usize, node: &str) -> Standing {
        let chain: Vec<Standing> = self
            .nmk_fact_chain(index, node)
            .iter()
            .map(|id| self.nmk_own_standing(index, id))
            .collect();
        Standing::effective(&chain)
    }

    /// Tell every K working on an open change at or below `node` (through the tree or the
    /// References of a coordination node) the fact `line` committed by `by`, scoped to the
    /// change's current plan; returns ("change→K" for each told, "change（node：line）" for each
    /// whose own narrower node states the same key, which wins there). The plan does not change.
    /// Example: fact 测试机：lab-b on task t3k4 replacing 测试机：lab-a, c3 with k1 on a step of it
    /// -> k1 reads "[约定更新] 订单导出 · 测试机：lab-b（取代 测试机：lab-a）…", (["c3→k1"], []); the
    /// step of c3 states 测试机：lab2 -> ([], ["c3（Alpha：测试机：lab2）"]).
    pub(super) fn nmk_deliver_fact(
        &mut self,
        index: usize,
        by: &str,
        node: &str,
        line: &str,
        replaced: Option<&str>,
    ) -> (Vec<String>, Vec<String>) {
        let label = self
            .nmk_requirement(index, node)
            .map_or_else(|| node.to_owned(), |node| node.label.clone());
        let instead = replaced
            .filter(|old| *old != line)
            .map(|old| format!("（取代 {old}）"))
            .unwrap_or_default();
        let section = crate::nmk_fact::section(line);
        let wanted = crate::nmk_fact::key(line).map(str::to_owned);
        let state = &self.slots[index].data.nmk;
        let targets: Vec<(String, String, u64, Vec<String>)> = state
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
                (
                    id.clone(),
                    change.target().to_owned(),
                    change.plan_round(),
                    workers,
                )
            })
            .collect();
        let mut delivered = Vec::new();
        let mut overridden = Vec::new();
        for (change, target, plan, workers) in targets {
            // A narrower node between the change's step and `node` stating the key wins there.
            let narrower = wanted.as_deref().and_then(|wanted| {
                self.nmk_fact_chain(index, &target)
                    .into_iter()
                    .take_while(|id| id != node)
                    .find_map(|id| {
                        let own = self.nmk_own_standing(index, &id);
                        let line = own
                            .env
                            .iter()
                            .chain(&own.rules)
                            .find(|line| crate::nmk_fact::key(line) == Some(wanted))?
                            .trim()
                            .trim_start_matches(['-', '*'])
                            .trim_start()
                            .to_owned();
                        let label = self
                            .nmk_requirement(index, &id)
                            .map_or(id.clone(), |n| n.label.clone());
                        Some(format!("{label}：{line}"))
                    })
            });
            if let Some(narrower) = narrower {
                overridden.push(format!("{change}（{narrower}）"));
                continue;
            }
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
        (delivered, overridden)
    }
}
