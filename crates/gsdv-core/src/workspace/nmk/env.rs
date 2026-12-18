//! The environment object in the runtime: gsdv owns the test machines. `env set` registers a
//! component's deploy and probe commands (any K, last write wins), `env use` asks for a machine
//! holding the K's candidate, and `env` shows them. Looking at a machine and deploying run in
//! the background; the drain applies what they found. [`WorkspaceRuntime::nmk_env_deploy_next`]
//! is the machine's lease (one deploy at a time, most urgent change first) and
//! [`WorkspaceRuntime::nmk_env_settle`] the one place uses whose work is over are dropped.
use super::result::Handled;
use super::*;
use crate::nmk_block::WaitTarget;
use crate::nmk_deploy::{DeployJob, DeployOutcome};
use crate::nmk_env::{NmkComponent, NmkDeployFailure, NmkDeploying, NmkEnvUse, NmkFingerprint};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkRole;
use crate::nmk_patch::{Containment, Need};
use crate::nmk_socket::Reply;
use serde_json::{Value, json};

/// The ledger part of `env use`, before the machine is looked at, e.g. k5 c12 on lab1.
#[derive(Debug, Clone)]
pub struct EnvBegin {
    /// The K, e.g. "k5".
    actor: String,
    /// Its change, e.g. "c12".
    change: String,
    /// Its plan.
    plan: u64,
    /// Machine, e.g. "lab1".
    machine: String,
    /// Absolute repository of the K's change.
    repo: PathBuf,
    /// (component, probe) of the repository's components on the machine.
    components: Vec<(String, String)>,
    /// What the K's candidate needs.
    need: Need,
    /// The K's worktree: gsdv deploys only what is committed there.
    tree: Option<PathBuf>,
}

/// A finished `env use` look for the drain.
pub struct EnvDone {
    /// Workspace.
    path: PathBuf,
    /// The command it answers.
    begin: EnvBegin,
    /// The command as journaled.
    command: Value,
    /// The caller waiting for the reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// What each component's probe saw, or why it could not.
    seen: Vec<(String, Result<NmkFingerprint, String>)>,
    /// Every component's build holds the candidate.
    held: bool,
    /// The K's worktree has uncommitted edits to tracked files (they are in no build).
    uncommitted: bool,
}

impl std::fmt::Debug for EnvDone {
    /// Name the command, e.g. "EnvDone(k5 lab1)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EnvDone({} {})", self.begin.actor, self.begin.machine)
    }
}

/// A finished deploy for the drain.
pub struct DeployDone {
    /// Workspace.
    path: PathBuf,
    /// Machine, e.g. "lab1".
    machine: String,
    /// The deploy's attempt identity.
    attempt: u64,
    /// The K whose request started it, e.g. "k5".
    asker: String,
    /// What came out.
    outcome: DeployOutcome,
}

impl std::fmt::Debug for DeployDone {
    /// Name the deploy, e.g. "DeployDone(lab1 81)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeployDone({} {})", self.machine, self.attempt)
    }
}

/// Probe every component and check its build holds `need`.
/// Example: lab1 svc at main, need c12's patch -> ([("svc", Ok(main))], false).
async fn look_use(begin: &EnvBegin) -> (Vec<(String, Result<NmkFingerprint, String>)>, bool) {
    let mut seen = Vec::new();
    let mut held = true;
    for (component, probe) in &begin.components {
        let print = crate::nmk_env::look(&begin.repo, probe).await;
        held &= match &print {
            Ok(print) if !print.dirty => matches!(
                crate::nmk_patch::holds(&begin.repo, &print.commit, &begin.need).await,
                Ok(Containment::Contained)
            ),
            _ => false,
        };
        seen.push((component.clone(), print));
    }
    (seen, held)
}

/// The refusal for a machine with no component of the K's repository.
/// Example: ("lab1", "svc") -> "lab1 上没有登记 svc 的组件：先 `env set lab1 <组件> --deploy …`…".
pub(super) fn no_component_text(machine: &str, repo: &Path) -> String {
    let name = repo.file_name().map_or_else(
        || "这个仓库".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    format!(
        "{machine} 上没有登记 {name} 的组件：先 `env set {machine} <组件> --deploy '<部署命令，在 gsdv 的构建检出里运行，{{rev}} 是它的提交>' --probe '<只读命令，服务就绪时才成功并打印它运行的提交，脏构建加 -dirty>'`，再 `env use {machine}`"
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

    /// What a K's candidate needs on a machine: its branch's product patch against its target
    /// branch plus its prerequisites'. Example: k5 on c12 -> Change {main, refs/heads/nmk/c12,
    /// [c2's range]}.
    fn nmk_env_need(&self, index: usize, agent: &str, change_id: &str) -> Result<Need, String> {
        let change = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .ok_or("unknown change")?;
        let branch = change
            .branches
            .get(agent)
            .ok_or("this assignment has no branch yet; wait for its worktree")?;
        let trunk = change
            .base
            .as_ref()
            .map(|base| base.branch.clone())
            .ok_or("this assignment has no target branch yet; wait for its worktree")?;
        Ok(Need::Change {
            trunk,
            head: format!("refs/heads/{branch}"),
            prereqs: self.nmk_prereq_ranges(index, change_id),
        })
    }

    /// The K's active assignment and plan, for env commands. Example: k5 on c12 plan 0 ->
    /// ("c12", 0); a K without work -> Err.
    fn nmk_env_assignment(&self, index: usize, actor: &str) -> Result<(String, u64), String> {
        if NmkRole::of(actor) != Some(NmkRole::K) {
            return Err("env use / env set are a K's commands".into());
        }
        let state = &self.slots[index].data.nmk;
        let change = state
            .active_assignment(actor)
            .ok_or("you have no assignment to use a test machine for")?;
        Ok((change.to_owned(), state.changes[change].plan_round()))
    }

    /// `env [MACHINE]`: machines, their components (commands, who registered them, commit last
    /// seen), who uses or waits, a deploy running or failed, variable names, and the progress
    /// lines. Example: `env lab1` -> {"machines": {"lab1": {...}}, "lines": ["lab1 · svc 3f2a1b4 ·
    /// 已就绪 · k5 在用"]}.
    pub(super) fn nmk_env_show(&self, index: usize, machine: Option<&str>) -> Reply {
        let state = &self.slots[index].data.nmk;
        let now = crate::file_sink::now_ms();
        let machines: serde_json::Map<String, Value> = state
            .envs
            .machines
            .iter()
            .filter(|(name, _)| machine.is_none_or(|wanted| wanted == name.as_str()))
            .map(|(name, m)| {
                (
                    name.clone(),
                    json!({"components": m.components, "uses": m.uses, "deploy": m.deploy,
                        "failure": m.failure, "vars": m.vars.keys().collect::<Vec<_>>()}),
                )
            })
            .collect();
        let lines: Vec<String> = crate::nmk_env::machine_lines(state, now)
            .into_iter()
            .filter(|line| machine.is_none_or(|wanted| wanted == line.machine))
            .map(|line| line.text(crate::data::AppLanguage::Chinese))
            .collect();
        if let Some(wanted) = machine
            && machines.is_empty()
        {
            return Ok(json!({"machine": wanted, "known": false,
                "next": format!("gsdv 还不知道 {wanted}：`env set {wanted} <组件> --deploy '<部署命令>' --probe '<只读命令>'` 登记一次")}));
        }
        Ok(json!({"machines": machines, "lines": lines}))
    }

    /// `env set MACHINE [COMPONENT] [--deploy CMD] [--probe CMD] [KEY=VALUE]...`: register or
    /// update a component's commands (any K, last write wins, journaled with who) and machine
    /// variables. A first registration needs both commands; the component belongs to the K's
    /// change's repository. Ks waiting for the machine get a deploy (a retry after a failure).
    /// Example: k3 `env set lab1 svc --deploy 'make deploy LAB=lab1' --probe 'cat REV'` ->
    /// {"component": "svc", "by": "k3"}.
    pub(super) fn nmk_env_set(
        &mut self,
        index: usize,
        actor: &str,
        machine: &str,
        component: Option<String>,
        (deploy, probe): (Option<String>, Option<String>),
        vars: Vec<(String, String)>,
    ) -> Reply {
        let (change, _) = self.nmk_env_assignment(index, actor)?;
        let state = &self.slots[index].data.nmk;
        let registered = match &component {
            None if deploy.is_some() || probe.is_some() => {
                return Err("--deploy / --probe go with a COMPONENT name".into());
            }
            None => None,
            Some(name) => {
                let existing = state
                    .envs
                    .machines
                    .get(machine)
                    .and_then(|m| m.components.get(name));
                let repo = match existing {
                    Some(existing) => existing.repo.clone(),
                    None => self
                        .nmk_change_repo(index, &state.changes[&change])
                        .map(Path::to_path_buf)
                        .ok_or("your change has no repository yet; wait for its worktree")?,
                };
                let deploy = deploy
                    .or_else(|| existing.map(|e| e.deploy.clone()))
                    .ok_or_else(|| format!("第一次登记 {machine} 上的 {name} 要带 --deploy '<部署命令，在 gsdv 的构建检出里运行，{{rev}} 是它的提交>'"))?;
                let probe = probe
                    .or_else(|| existing.map(|e| e.probe.clone()))
                    .ok_or_else(|| format!("第一次登记 {machine} 上的 {name} 要带 --probe '<只读命令，服务就绪时才成功并打印它运行的提交，脏构建加 -dirty>'"))?;
                Some((
                    name.clone(),
                    NmkComponent {
                        repo,
                        deploy,
                        probe,
                        by: actor.to_owned(),
                        seen: existing.and_then(|e| e.seen.clone()),
                    },
                ))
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
        let waiting = entry.uses.iter().filter(|used| !used.granted).count();
        // A deploy running with the old commands of this repository stops and runs again with
        // the new ones (e.g. a probe that could never succeed).
        let rerun = registered.as_ref().is_some_and(|(_, component)| {
            entry
                .deploy
                .as_ref()
                .is_some_and(|deploy| deploy.repo == component.repo)
        });
        nmk_journal::record(
            &path,
            NmkEvent::Env,
            json!({"op": "set", "machine": machine, "by": actor, "component": component,
                "deploy": registered.as_ref().map(|(_, r)| &r.deploy),
                "probe": registered.as_ref().map(|(_, r)| &r.probe),
                "vars": vars.iter().map(|(key, _)| key).collect::<Vec<_>>()}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        if rerun
            && let Some(flag) = self
                .nmk_view(&path)
                .and_then(|view| view.deploys_live.get(machine))
        {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // A fix of the commands retries for the Ks still waiting.
        let deploying = waiting > 0 && self.nmk_env_deploy_next(index, machine);
        Ok(
            json!({"machine": machine, "component": component, "by": actor,
            "vars": vars.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            "deploying_for_waiting": deploying}),
        )
    }

    /// `env use MACHINE`: look at the machine for the K's candidate in the background.
    /// Example: k5 `env use lab1` on c12 in svc, lab1 has svc registered -> Env (probe svc).
    pub(super) fn nmk_env_use(
        &mut self,
        index: usize,
        actor: &str,
        machine: &str,
    ) -> Result<Handled, String> {
        let (change, plan) = self.nmk_env_assignment(index, actor)?;
        let state = &self.slots[index].data.nmk;
        let repo_rel = self
            .nmk_change_repo(index, &state.changes[&change])
            .map(Path::to_path_buf)
            .ok_or("your change has no repository yet; wait for its worktree")?;
        let components: Vec<(String, String)> = state
            .envs
            .machines
            .get(machine)
            .map(|m| {
                m.components
                    .iter()
                    .filter(|(_, component)| component.repo == repo_rel)
                    .map(|(name, component)| (name.clone(), component.probe.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if components.is_empty() {
            return Err(no_component_text(machine, &repo_rel));
        }
        let need = self.nmk_env_need(index, actor, &change)?;
        Ok(Handled::Env(
            self.slots[index].data.path.clone(),
            EnvBegin {
                actor: actor.to_owned(),
                change,
                plan,
                machine: machine.to_owned(),
                repo: self.nmk_repo_path(index, &repo_rel),
                components,
                need,
                tree: state.worktrees.get(actor).map(|tree| tree.path.clone()),
            },
        ))
    }

    /// Look at the machine in the background; the reply waits for it.
    pub(super) fn nmk_env_spawn(
        &mut self,
        path: PathBuf,
        begin: EnvBegin,
        command: Value,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let (seen, held) = look_use(&begin).await;
            // Uncommitted work is in no build gsdv deploys: the K hears so.
            let uncommitted = match &begin.tree {
                Some(tree) => !matches!(
                    crate::nmk_git::git_exit(tree, &["diff", "--quiet", "HEAD"], &[]).await,
                    Ok((true, _, _))
                ),
                None => false,
            };
            let done = EnvDone {
                path,
                begin,
                command,
                reply,
                seen,
                held,
                uncommitted,
            };
            (tx)(RuntimeEvent::EnvChecked(Box::new(done)));
        });
    }

    /// Apply an `env use` look and answer the K: granted when the machine holds its candidate,
    /// else it waits (a hold on the machine, released by the deploy) and the machine's lease
    /// starts a deploy. Journaled like any command.
    pub(super) fn nmk_env_checked(&mut self, done: EnvDone) {
        let EnvDone {
            path,
            begin,
            command,
            reply,
            seen,
            held,
            uncommitted,
        } = done;
        let result = match self.slot_index_by_path(&path) {
            None => Err("workspace closed before completion".to_owned()),
            Some(index) => self
                .nmk_env_use_apply(index, begin, seen, held)
                .map(|mut reply| {
                    if uncommitted {
                        reply["uncommitted"] = json!("你的 worktree 有未提交的改动，不在任何构建里：gsdv 只部署提交过的分支，提交后再 `env use`");
                    }
                    reply
                }),
        };
        nmk_journal::record(
            &path,
            NmkEvent::Cmd,
            json!({"agent": command.get("agent"), "command": command.get("command"),
                "ok": result.is_ok(), "reply": result.as_ref().ok(),
                "error": result.as_ref().err()}),
        );
        let _ = reply.send(result);
    }

    /// Record what probes saw on a machine's components (the machine lines show it).
    /// Example: ("lab1", [("svc", 283ba1b2…)]) -> lab1's svc seen at 283ba1b2.
    pub(super) fn nmk_env_seen(
        &mut self,
        index: usize,
        machine: &str,
        seen: &[(String, NmkFingerprint)],
    ) {
        let Some(m) = self.slots[index].data.nmk.envs.machines.get_mut(machine) else {
            return;
        };
        for (component, print) in seen {
            if let Some(registered) = m.components.get_mut(component) {
                registered.seen = Some(print.clone());
            }
        }
        if !seen.is_empty() {
            self.mark_workspace_store_dirty();
        }
    }

    /// The drain half of `env use`.
    fn nmk_env_use_apply(
        &mut self,
        index: usize,
        begin: EnvBegin,
        seen: Vec<(String, Result<NmkFingerprint, String>)>,
        held: bool,
    ) -> Reply {
        let EnvBegin {
            actor,
            change,
            plan,
            machine,
            ..
        } = begin;
        let (current, current_plan) = self.nmk_env_assignment(index, &actor)?;
        if current != change || current_plan != plan {
            return Err(
                "your assignment moved while the machine was looked at; run env use again".into(),
            );
        }
        let prints: Vec<(String, NmkFingerprint)> = seen
            .iter()
            .filter_map(|(component, print)| {
                Some((component.clone(), print.as_ref().ok()?.clone()))
            })
            .collect();
        self.nmk_env_seen(index, &machine, &prints);
        let path = self.slots[index].data.path.clone();
        let now = crate::file_sink::now_ms();
        let entry = self.slots[index]
            .data
            .nmk
            .envs
            .machines
            .entry(machine.clone())
            .or_default();
        let since = entry
            .uses
            .iter()
            .find(|used| used.agent == actor && used.change == change && !used.granted)
            .map_or(now, |used| used.since);
        entry.uses.retain(|used| used.agent != actor);
        entry.uses.push(NmkEnvUse {
            agent: actor.clone(),
            change: change.clone(),
            plan,
            granted: held,
            since,
        });
        let builds: Vec<String> = seen
            .iter()
            .map(|(component, print)| match print {
                Ok(print) => format!(
                    "{component} {}{}",
                    crate::nmk_env::short(&print.commit),
                    if print.dirty { "-dirty" } else { "" }
                ),
                Err(error) => format!("{component} 读不出（{error}）"),
            })
            .collect();
        nmk_journal::record(
            &path,
            NmkEvent::Env,
            json!({"op": "use", "machine": machine, "agent": actor, "change": change,
                "granted": held, "builds": builds}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        if held {
            return Ok(
                json!({"machine": machine, "granted": true, "builds": builds,
                "next": format!("{machine} 已含你的改动，可以在上面验证")}),
            );
        }
        // Wait like `depend`: the deploy that holds the candidate releases it.
        let target = WaitTarget::Env {
            machine: machine.clone(),
            agent: actor.clone(),
        };
        self.nmk_hold_waiting(
            index,
            &change,
            crate::nmk_block::BlockedAction::Work {
                agent: actor.clone(),
            },
            "",
            super::block::HoldWait::Add(target),
        );
        self.nmk_env_deploy_next(index, &machine);
        let mut reply = json!({"machine": machine, "waiting": true, "builds": builds,
            "next": format!("gsdv 部署一个含你改动的构建到 {machine}，等它的探测报出这个构建（服务就绪）后通知你，不用自己等启动。结束本轮（worktree 可能先让给别的 K）")});
        // A probe that fails now is either a service that is down or a wrong probe; only the
        // K can tell, and a wrong one would hold every waiter for the whole readiness bound.
        let failing: Vec<String> = seen
            .iter()
            .filter_map(|(component, print)| {
                Some(format!("{component}：{}", print.as_ref().err()?))
            })
            .collect();
        if !failing.is_empty() {
            reply["probe_failing"] = json!(format!(
                "探测命令现在就失败（{}）。部署后 gsdv 等它成功，最多 10 分钟；如果是探测命令本身写错了（地址、路径），现在就用 `env set {machine} <组件> --probe '…'` 改好，不要等",
                failing.join("；")
            ));
        }
        Ok(reply)
    }

    /// The machine's lease: start the next deploy unless one runs. The waiting K whose change is
    /// most urgent asks (gsdv's priority: what others wait on first; ties in request order); the build merges its branch with every other branch on the machine for the same
    /// repository and target branch (waiting first, then those using it), so one deploy serves
    /// them all. Returns whether a deploy runs now.
    /// Example: k5 (c12) and k7 (c14) wait on lab1 svc -> deploy main + nmk/c12 + nmk/c14.
    pub(super) fn nmk_env_deploy_next(&mut self, index: usize, machine: &str) -> bool {
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        let Some(m) = state.envs.machines.get(machine) else {
            return false;
        };
        if m.deploy.is_some() {
            return true;
        }
        // Repository and target branch of a use, e.g. ("svc", "main").
        let lane = |used: &NmkEnvUse| {
            let change = state.changes.get(&used.change)?;
            Some((
                self.nmk_change_repo(index, change)?.to_path_buf(),
                change.base.as_ref()?.branch.clone(),
            ))
        };
        // The waiting use of the most urgent change asks (others wait on it); ties by request.
        let waiting: Vec<(usize, &NmkEnvUse)> = m
            .uses
            .iter()
            .enumerate()
            .filter(|(_, used)| !used.granted && crate::nmk_env::use_current(state, used))
            .collect();
        let ranks = if waiting.len() > 1 {
            self.nmk_priorities(index)
        } else {
            BTreeMap::new()
        };
        let Some(asker) = waiting
            .into_iter()
            .max_by_key(|(at, used)| {
                (
                    ranks.get(&used.change).copied().unwrap_or_default(),
                    std::cmp::Reverse(*at),
                )
            })
            .map(|(_, used)| used.clone())
        else {
            return false;
        };
        let Some(own) = lane(&asker) else {
            return false;
        };
        let same = |used: &&NmkEnvUse| used.agent != asker.agent && lane(used) == Some(own.clone());
        let mut members: Vec<&NmkEnvUse> = vec![&asker];
        members.extend(m.uses.iter().filter(|used| !used.granted).filter(same));
        members.extend(m.uses.iter().filter(|used| used.granted).filter(same));
        let branches: Vec<(String, String)> = members
            .iter()
            .filter_map(|used| {
                let branch = state.changes.get(&used.change)?.branches.get(&used.agent)?;
                Some((used.change.clone(), format!("refs/heads/{branch}")))
            })
            .collect();
        let (repo_rel, trunk) = own;
        let checks: Vec<(String, Need)> = m
            .uses
            .iter()
            .filter(|used| lane(used).is_some_and(|(repo, _)| repo == repo_rel))
            .filter_map(|used| {
                Some((
                    used.agent.clone(),
                    self.nmk_env_need(index, &used.agent, &used.change).ok()?,
                ))
            })
            .collect();
        let components: Vec<(String, String, String)> = m
            .components
            .iter()
            .filter(|(_, component)| component.repo == repo_rel)
            .map(|(name, c)| (name.clone(), c.deploy.clone(), c.probe.clone()))
            .collect();
        if components.is_empty() || branches.is_empty() {
            return false;
        }
        let job = DeployJob {
            workspace: path.clone(),
            repo: self.nmk_repo_path(index, &repo_rel),
            repo_key: self.nmk_repo_key(index, &repo_rel),
            machine: machine.to_owned(),
            trunk,
            branches: branches.clone(),
            components,
            vars: m.vars.clone(),
            checks,
            superseded: Default::default(),
        };
        let attempt = rand::random::<u64>() >> 12;
        let superseded = job.superseded.clone();
        let changes: Vec<String> = branches.into_iter().map(|(change, _)| change).collect();
        if let Some(m) = self.slots[index].data.nmk.envs.machines.get_mut(machine) {
            m.deploy = Some(NmkDeploying {
                repo: repo_rel,
                changes: changes.clone(),
                since: crate::file_sink::now_ms(),
                attempt,
            });
        }
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .deploys_live
            .insert(machine.to_owned(), superseded);
        nmk_journal::record(
            &path,
            NmkEvent::Env,
            json!({"op": "deploy", "machine": machine, "asker": asker.agent, "changes": changes,
                "attempt": attempt}),
        );
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        let tx = self.app_event_tx.clone();
        let machine = machine.to_owned();
        let asker = asker.agent;
        crate::task::spawn_on(&self.background_runtime, async move {
            let outcome = crate::nmk_deploy::run(&job).await;
            let done = DeployDone {
                path,
                machine,
                attempt,
                asker,
                outcome,
            };
            (tx)(RuntimeEvent::EnvDeployed(Box::new(done)));
        });
        true
    }

    /// Start every machine's deploy again after a restart or a resumed workspace (a deploy that
    /// was running when gsdv stopped runs once more); a failed one waits for `env set`.
    pub(super) fn nmk_env_resume(&mut self, index: usize) {
        let live = self
            .nmk_view(&self.slots[index].data.path)
            .map(|view| view.deploys_live.clone())
            .unwrap_or_default();
        let machines: Vec<String> = self.slots[index]
            .data
            .nmk
            .envs
            .machines
            .iter_mut()
            .filter(|(name, _)| !live.contains_key(*name))
            .map(|(name, m)| {
                m.deploy = None;
                name.clone()
            })
            .collect();
        for machine in machines {
            let failed = self.slots[index].data.nmk.envs.machines[&machine]
                .failure
                .is_some();
            if !failed {
                self.nmk_env_deploy_next(index, &machine);
            }
        }
    }

    /// Apply a finished deploy: release every K whose candidate the build now holds; tell a K
    /// using the machine whose candidate it no longer holds; send a failure to the K that last
    /// registered the component's commands (releasing its own wait there, if it waits: it is the
    /// one to fix them). Then the next deploy, if Ks still wait.
    pub(super) fn nmk_env_deployed(&mut self, done: DeployDone) {
        let DeployDone {
            path,
            machine,
            attempt,
            asker,
            outcome,
        } = done;
        let Some(index) = self.slot_index_by_path(&path) else {
            return;
        };
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .deploys_live
            .remove(&machine);
        let Some(m) = self.slots[index].data.nmk.envs.machines.get_mut(&machine) else {
            return;
        };
        if m.deploy.as_ref().map(|d| d.attempt) != Some(attempt) {
            return;
        }
        m.deploy = None;
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        match outcome {
            DeployOutcome::Deployed {
                rev,
                included,
                seen,
                holds,
            } => {
                self.nmk_env_seen(index, &machine, &seen);
                let m = self.slots[index]
                    .data
                    .nmk
                    .envs
                    .machines
                    .get_mut(&machine)
                    .expect("machine");
                m.failure = None;
                let mut released = Vec::new();
                let mut lost = Vec::new();
                let mut missed = Vec::new();
                for (agent, held) in &holds {
                    let Some(at) = m.uses.iter().position(|used| used.agent == *agent) else {
                        continue;
                    };
                    let granted = m.uses[at].granted;
                    let merged = included.contains(&m.uses[at].change);
                    match (*held, granted) {
                        (true, false) => {
                            m.uses[at].granted = true;
                            released.push(agent.clone());
                        }
                        (false, true) => {
                            let gone = m.uses.remove(at);
                            lost.push((agent.clone(), gone.change, gone.plan));
                        }
                        (false, false) if merged => {
                            m.uses.remove(at);
                            missed.push(agent.clone());
                        }
                        _ => {}
                    }
                }
                nmk_journal::record(
                    &path,
                    NmkEvent::Env,
                    json!({"op": "deployed", "machine": machine, "rev": rev, "changes": included,
                        "released": released, "lost": lost.iter().map(|(a, _, _)| a).collect::<Vec<_>>(),
                        "missed": missed}),
                );
                let short = crate::nmk_env::short(&rev).to_owned();
                for agent in &released {
                    let why = format!("{machine} 已部署 {short}（含你的改动），可以在上面验证");
                    self.nmk_release_env(index, &machine, agent, &why);
                }
                for (agent, change, plan) in &lost {
                    let text = format!(
                        "{machine} 重新部署为 {short}，不再含你的改动；在旧构建上取得的证据照旧有效，还要在上面验就再 `env use {machine}`"
                    );
                    self.nmk_notify(
                        index,
                        agent,
                        None,
                        MailEntry::new(Some((change, *plan)), text),
                    );
                }
                for agent in &missed {
                    let why = format!(
                        "{machine} 部署的 {short} 合入了你的分支却仍不含你的改动：把目标分支合进你的分支、提交后再 `env use {machine}`"
                    );
                    self.nmk_release_env(index, &machine, agent, &why);
                }
            }
            DeployOutcome::Superseded => {
                nmk_journal::record(
                    &path,
                    NmkEvent::Env,
                    json!({"op": "superseded", "machine": machine, "attempt": attempt}),
                );
            }
            DeployOutcome::Conflict(files) => {
                let m = self.slots[index]
                    .data
                    .nmk
                    .envs
                    .machines
                    .get_mut(&machine)
                    .expect("machine");
                m.uses.retain(|used| used.agent != asker);
                nmk_journal::record(
                    &path,
                    NmkEvent::Env,
                    json!({"op": "conflict", "machine": machine, "agent": asker, "files": files}),
                );
                let why = format!(
                    "{machine} 的部署没开始：你的分支和目标分支冲突（{}）。把目标分支合进你的分支、提交后再 `env use {machine}`",
                    crate::nmk_branch::sample(&files)
                );
                self.nmk_release_env(index, &machine, &asker, &why);
            }
            DeployOutcome::Failed {
                component,
                error,
                unready,
            } => {
                let now = crate::file_sink::now_ms();
                let name = component.clone().unwrap_or_default();
                let m = self.slots[index]
                    .data
                    .nmk
                    .envs
                    .machines
                    .get_mut(&machine)
                    .expect("machine");
                let (count, since) = match &m.failure {
                    Some(failure) if failure.component == name => {
                        (failure.count + 1, failure.since)
                    }
                    _ => (1, now),
                };
                m.failure = Some(NmkDeployFailure {
                    component: name,
                    error: error.clone(),
                    count,
                    since,
                    unready,
                });
                // A component's failure is its commands': the K that registered them fixes them.
                let owner = component
                    .as_ref()
                    .and_then(|c| m.components.get(c))
                    .map_or_else(|| asker.clone(), |c| c.by.clone());
                nmk_journal::record(
                    &path,
                    NmkEvent::Env,
                    json!({"op": "failed", "machine": machine, "component": component,
                        "count": count, "unready": unready, "to": owner, "error": error}),
                );
                let text = match &component {
                    Some(c) if unready => format!(
                        "[部署失败] gsdv 在 {machine} 上部署了 {c}，但它没有就绪（第 {count} 次，用的是你登记的命令）：\n{error}\n探测命令就是就绪判据：服务起来并报出部署的提交才成功。修好部署或探测命令后 `env set {machine} {c} --deploy '…' --probe '…'`，gsdv 会为等着的 K 重试"
                    ),
                    Some(c) => format!(
                        "[部署失败] gsdv 在 {machine} 上部署 {c} 失败（第 {count} 次，用的是你登记的命令）：\n{error}\n修好命令后 `env set {machine} {c} --deploy '…' --probe '…'`，gsdv 会为等着的 K 重试"
                    ),
                    None => format!("[部署失败] gsdv 没能为 {machine} 准备构建：{error}"),
                };
                // The fixer itself waiting there would wait for its own fix: its wait ends with
                // the failure (it fixes, then `env use` again); other waiters stay, and the next
                // `env set` (or `env use`) retries for them.
                let m = self.slots[index]
                    .data
                    .nmk
                    .envs
                    .machines
                    .get_mut(&machine)
                    .expect("machine");
                let own_wait = m
                    .uses
                    .iter()
                    .position(|used| used.agent == owner && !used.granted);
                if let Some(at) = own_wait {
                    m.uses.remove(at);
                    let why =
                        format!("{text}\n你自己也在等 {machine}：修好后再 `env use {machine}`");
                    self.nmk_release_env(index, &machine, &owner, &why);
                    return;
                }
                let state = &self.slots[index].data.nmk;
                let scope = state.active_assignment(&owner).and_then(|change| {
                    Some((change.to_owned(), state.changes.get(change)?.plan_round()))
                });
                self.nmk_notify(
                    index,
                    &owner,
                    None,
                    MailEntry::new(scope.as_ref().map(|(c, p)| (c.as_str(), *p)), text),
                );
                return;
            }
        }
        self.nmk_env_deploy_next(index, &machine);
    }

    /// Drop uses whose work is over and release the holds of those that were still waiting.
    /// Called whenever work moves (a delivery, a landing, a queue advance).
    /// Example: k5 delivered c12 while waiting on lab1 -> its use is gone.
    pub(super) fn nmk_env_settle(&mut self, index: usize) {
        if self.slots[index].data.nmk.envs.machines.is_empty() {
            return;
        }
        let dropped = crate::nmk_env::settle(&mut self.slots[index].data.nmk);
        if dropped.is_empty() {
            return;
        }
        self.mark_workspace_store_dirty();
        self.mark_nmk_topology_dirty(index);
        for (machine, agent) in dropped {
            self.nmk_release_env(index, &machine, &agent, &format!("{machine} 的使用已结束"));
        }
    }
}
