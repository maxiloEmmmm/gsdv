//! Test machines in the runtime: `env set` registers a component's read-only probe (any K, last
//! write wins) and machine variables, `env` shows them. gsdv never takes or deploys a machine;
//! the probe is read only when a K delivers `--on MACHINE` (see `result.rs`).
use super::*;
use crate::nmk_env::NmkComponent;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::NmkRole;
use crate::nmk_socket::Reply;
use serde_json::{Value, json};

/// The refusal for a machine with no component of the K's repository.
/// Example: ("lab1", "svc") -> "lab1 上没有登记 svc 的组件：先 `env set lab1 <组件> --probe …`，再 result".
pub(super) fn no_component_text(machine: &str, repo: &Path) -> String {
    let name = repo.file_name().map_or_else(
        || "这个仓库".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    format!(
        "{machine} 上没有登记 {name} 的组件：先 `env set {machine} <组件> --probe '<只读命令，打印机器上部署的提交，脏构建加 -dirty>'`，再 result"
    )
}

impl WorkspaceRuntime {
    /// Landed squash ranges of the changes that implemented the prerequisites (`前置`) of a
    /// change's step, in its repository, latest landed first: what a test machine must hold
    /// besides the change itself. Example: c12 on a step after c2's step, c2 landed 1b42..7c0d
    /// -> [1b42..7c0d]; a step without prerequisites -> [].
    pub(super) fn nmk_prereq_ranges(
        &self,
        index: usize,
        change_id: &str,
    ) -> Vec<crate::nmk_patch::Range> {
        let state = &self.slots[index].data.nmk;
        let Some(change) = state.changes.get(change_id) else {
            return Vec::new();
        };
        let Some(node) = self.nmk_requirement(index, change.target()) else {
            return Vec::new();
        };
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let Some(at) = graph.find(&node.spec_id) else {
            return Vec::new();
        };
        let parts: BTreeSet<&str> = graph
            .waits(at)
            .iter()
            .map(|wait| graph.nodes[wait.from].id.as_str())
            .collect();
        // Whether a requirement node is a part or below one, walking up its parents.
        let within = |id: &str| {
            let mut at = self.nmk_requirement(index, id);
            for _ in 0..16 {
                let Some(current) = at else {
                    return false;
                };
                if parts.contains(current.spec_id.as_str()) {
                    return true;
                }
                at = current
                    .parent
                    .as_deref()
                    .and_then(|parent| self.nmk_requirement(index, parent));
            }
            false
        };
        let mut landed: Vec<(u64, crate::nmk_patch::Range)> = state
            .changes
            .values()
            .filter(|other| self.nmk_change_repo(index, other) == Some(node.repo.as_path()))
            .filter(|other| within(other.target()))
            .filter_map(|other| Some((other.landed_at?, other.landed_range.clone()?)))
            .collect();
        landed.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        landed.into_iter().map(|(_, range)| range).collect()
    }

    /// `env [MACHINE]`: machines, their components (repository, probe) and variable names.
    /// Example: `env lab1` -> {"machines": {"lab1": {"components": {"svc": {...}}, "vars": []}}}.
    pub(super) fn nmk_env_show(&self, index: usize, machine: Option<&str>) -> Reply {
        let state = &self.slots[index].data.nmk;
        let machines: serde_json::Map<String, Value> = state
            .envs
            .machines
            .iter()
            .filter(|(name, _)| machine.is_none_or(|wanted| wanted == name.as_str()))
            .map(|(name, m)| {
                (
                    name.clone(),
                    json!({"components": m.components,
                        "vars": m.vars.keys().collect::<Vec<_>>()}),
                )
            })
            .collect();
        if let Some(wanted) = machine
            && machines.is_empty()
        {
            return Ok(json!({"machine": wanted, "known": false,
                "next": format!("gsdv 还不知道 {wanted}：`env set {wanted} <组件> --probe '<只读命令>'` 登记一次")}));
        }
        Ok(json!({"machines": machines}))
    }

    /// `env set MACHINE [COMPONENT --probe CMD] [KEY=VALUE]...`: register or update a component's
    /// probe (any K with work, last write wins, journaled with who) and machine variables. The
    /// component belongs to the K's change's repository.
    /// Example: k3 `env set lab1 svc --probe 'cat REV'` -> {"component": "svc", "by": "k3"}.
    pub(super) fn nmk_env_set(
        &mut self,
        index: usize,
        actor: &str,
        machine: &str,
        component: Option<String>,
        probe: Option<String>,
        vars: Vec<(String, String)>,
    ) -> Reply {
        if NmkRole::of(actor) != Some(NmkRole::K) {
            return Err("env set is a K's command".into());
        }
        let state = &self.slots[index].data.nmk;
        let change = state
            .active_assignment(actor)
            .ok_or("you have no assignment to register a test machine for")?;
        let registered = match (&component, probe) {
            (None, Some(_)) => return Err("--probe goes with a COMPONENT name".into()),
            (None, None) => None,
            (Some(_), None) => {
                return Err(format!(
                    "env set {machine} <组件> 要带 --probe '<只读命令，打印机器上部署的提交，脏构建加 -dirty>'"
                ));
            }
            (Some(name), Some(probe)) => {
                let existing = state
                    .envs
                    .machines
                    .get(machine)
                    .and_then(|m| m.components.get(name));
                let repo = match existing {
                    Some(existing) => existing.repo.clone(),
                    None => self
                        .nmk_change_repo(index, &state.changes[change])
                        .map(Path::to_path_buf)
                        .ok_or("your change has no repository yet; wait for its worktree")?,
                };
                Some((name.clone(), NmkComponent { repo, probe }))
            }
        };
        let path = self.slots[index].data.path.clone();
        let entry = self.slots[index]
            .data
            .nmk
            .envs
            .machines
            .entry(machine.to_owned())
            .or_default();
        for (key, value) in &vars {
            entry.vars.insert(key.clone(), value.clone());
        }
        if let Some((name, registered)) = &registered {
            entry.components.insert(name.clone(), registered.clone());
        }
        let keys: Vec<&String> = vars.iter().map(|(key, _)| key).collect();
        nmk_journal::record(
            &path,
            NmkEvent::Env,
            json!({"op": "set", "machine": machine, "by": actor, "component": component,
                "probe": registered.as_ref().map(|(_, r)| &r.probe), "vars": keys}),
        );
        self.mark_workspace_store_dirty();
        Ok(json!({"machine": machine, "component": component, "by": actor, "vars": keys}))
    }
}
