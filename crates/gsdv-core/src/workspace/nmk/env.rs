//! The environment object's commands in the runtime: `env` (show), `env need` (use a machine,
//! wait for the maintainer's deploy), `env set` (record a deploy and its probe, or machine
//! variables) and `env release`. Looking at a machine (probes, content checks) runs in the
//! background; the drain applies what it saw ([`WorkspaceRuntime::nmk_env_checked`]).
//! [`WorkspaceRuntime::nmk_env_settle`] is the one place uses are granted, dropped and their
//! waiters released.
use super::result::Handled;
use super::*;
use crate::nmk_block::WaitTarget;
use crate::nmk_env::{NmkComponent, NmkEnvUse, NmkFingerprint, NmkWant};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkRole;
use crate::nmk_patch::{Containment, Need};
use crate::nmk_socket::Reply;
use serde_json::{Value, json};

/// One component requirement to look at in the background, e.g. svc ⊇ HEAD on lab1.
#[derive(Debug, Clone)]
pub(super) struct WantCheck {
    /// Component, e.g. "svc".
    component: String,
    /// As the K wrote it, e.g. "HEAD".
    rev: String,
    /// What to resolve to the wanted commit, e.g. "refs/heads/nmk/c12".
    spec: String,
    /// Absolute repository of the component.
    repo: PathBuf,
    /// The maintainer's probe.
    probe: String,
    /// What the build must hold.
    need: Need,
}

/// A want of someone's use to check again after a deploy, e.g. k5's svc ⊇ HEAD.
#[derive(Debug, Clone)]
pub(super) struct Recheck {
    /// The K whose use it is, e.g. "k5".
    agent: String,
    /// Its change, e.g. "c12".
    change: String,
    /// What the build must hold.
    need: Need,
}

/// What an env command needs looked at.
#[derive(Debug, Clone)]
pub(super) enum EnvOp {
    /// `env need`: the K's use of the machine.
    Need {
        /// Its change, e.g. "c12".
        change: String,
        /// Its plan.
        plan: u64,
        /// `--alone`.
        exclusive: bool,
        /// Wants on components others maintain.
        checks: Vec<WantCheck>,
        /// Components the K deploys itself (none or a free maintainer), e.g. ["web"].
        own: Vec<String>,
    },
    /// `env set COMPONENT@REV`: the K's deploy.
    Set {
        /// The K's change, e.g. "c3".
        change: String,
        /// Component, e.g. "svc".
        component: String,
        /// Workspace-relative repository, as the ledger keeps it.
        repo_rel: PathBuf,
        /// Absolute repository.
        repo: PathBuf,
        /// What to resolve to the declared commit, e.g. "refs/heads/nmk/c3" or "4905c24".
        spec: String,
        /// The probe, e.g. "ssh lab1 cat /opt/svc/REV".
        probe: String,
        /// Every want on this component to check against the new build.
        rechecks: Vec<Recheck>,
    },
}

/// The ledger part of an env command, before the machine is looked at.
#[derive(Debug, Clone)]
pub struct EnvBegin {
    /// The K, e.g. "k5".
    actor: String,
    /// Machine, e.g. "lab1".
    machine: String,
    /// What is looked at.
    op: EnvOp,
}

/// What one want's look found.
#[derive(Debug, Clone)]
struct WantSeen {
    /// The want's component.
    component: String,
    /// As written.
    rev: String,
    /// Resolved commit (empty when it could not be resolved).
    commit: String,
    /// The build holds it.
    met: bool,
    /// What the probe saw, when it ran.
    seen: Option<NmkFingerprint>,
    /// Why it is not met, for the K, e.g. "lab1 上的 svc 是 283ba1b2，缺 …".
    why: Option<String>,
}

/// What the background look found, per op.
#[derive(Debug)]
enum EnvSeen {
    /// `env need`: each want.
    Need(Vec<WantSeen>),
    /// `env set`: the deployed build and each recheck's outcome (agent, met).
    Set {
        /// What the probe saw.
        seen: NmkFingerprint,
        /// (agent, change, met) of each recheck.
        rechecks: Vec<(String, String, bool)>,
    },
}

/// A finished look for the drain.
pub struct EnvDone {
    /// Workspace.
    path: PathBuf,
    /// The command it answers.
    begin: EnvBegin,
    /// The command as journaled.
    command: Value,
    /// The caller waiting for the reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// What was seen, or why the command is refused.
    outcome: Result<EnvSeen, String>,
}

impl std::fmt::Debug for EnvDone {
    /// Name the command, e.g. "EnvDone(k5 lab1)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EnvDone({} {})", self.begin.actor, self.begin.machine)
    }
}

/// Resolve `spec` to a commit in `repo`, e.g. "refs/heads/nmk/c12" -> "9eba316…".
async fn resolve(repo: &Path, spec: &str) -> Result<String, String> {
    let rev = format!("{spec}^{{commit}}");
    match crate::nmk_git::git_exit(repo, &["rev-parse", "--verify", "-q", &rev], &[]).await {
        Ok((true, out, _)) => Ok(out.trim().to_owned()),
        _ => Err(format!("{spec} 不是仓库 {} 里的提交", repo.display())),
    }
}

/// Look at one want: probe the component, check its build holds what is needed.
/// Example: svc ⊇ HEAD with lab1 at 283ba1b2 -> met false, why "lab1 上的 svc 是 283ba1b2，缺 …".
async fn look_want(machine: &str, check: &WantCheck) -> WantSeen {
    let mut out = WantSeen {
        component: check.component.clone(),
        rev: check.rev.clone(),
        commit: resolve(&check.repo, &check.spec).await.unwrap_or_default(),
        met: false,
        seen: None,
        why: None,
    };
    let print = match crate::nmk_env::look(&check.repo, &check.probe).await {
        Ok(print) => print,
        Err(error) => {
            out.why = Some(format!(
                "{machine} 上的 {} 读不出来：{error}",
                check.component
            ));
            return out;
        }
    };
    out.seen = Some(print.clone());
    if print.dirty {
        out.why = Some(format!(
            "{machine} 上的 {} 是带未提交修改的构建",
            check.component
        ));
        return out;
    }
    match crate::nmk_patch::holds(&check.repo, &print.commit, &check.need).await {
        Ok(Containment::Contained) => out.met = true,
        Ok(Containment::Missing(files)) => {
            out.why = Some(crate::nmk_env::missing_text(
                machine,
                &check.component,
                &print.commit,
                &files,
            ));
        }
        Err(error) => out.why = Some(format!("gsdv 没法比较：{error:#}")),
    }
    out
}

/// Run the background half of an env command. Example: `env set lab1 svc@HEAD` -> the probe
/// prints k1's HEAD -> Set {seen, rechecks}.
async fn look(begin: &EnvBegin) -> Result<EnvSeen, String> {
    match &begin.op {
        EnvOp::Need { checks, .. } => {
            let mut seen = Vec::new();
            for check in checks {
                seen.push(look_want(&begin.machine, check).await);
            }
            Ok(EnvSeen::Need(seen))
        }
        EnvOp::Set {
            component,
            repo,
            spec,
            probe,
            rechecks,
            ..
        } => {
            let declared = resolve(repo, spec).await?;
            let print = crate::nmk_env::look(repo, probe)
                .await
                .map_err(|error| format!("{} 上的 {component}：{error}", begin.machine))?;
            if print.dirty {
                return Err(format!(
                    "{} 上的 {component} 是带未提交修改的构建（{}-dirty）：先提交（几个分支一起时提交成联合候选），部署后再 env set",
                    begin.machine,
                    crate::nmk_env::short(&print.commit)
                ));
            }
            if print.commit != declared {
                return Err(format!(
                    "探测看到 {} 上的 {component} 是 {}，不是你登记的 {spec}（{}）：部署好再 env set，或改探测命令",
                    begin.machine,
                    crate::nmk_env::short(&print.commit),
                    crate::nmk_env::short(&declared)
                ));
            }
            let mut out = Vec::new();
            for recheck in rechecks {
                let met = matches!(
                    crate::nmk_patch::holds(repo, &print.commit, &recheck.need).await,
                    Ok(Containment::Contained)
                );
                out.push((recheck.agent.clone(), recheck.change.clone(), met));
            }
            Ok(EnvSeen::Set {
                seen: print,
                rechecks: out,
            })
        }
    }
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

    /// What a K's use must hold for `rev` of a component in its change's repository: HEAD is
    /// its branch (the change's product patch plus its prerequisites'), anything else a commit.
    /// Example: (c12, "HEAD") -> ("refs/heads/nmk/c12", Change {main, nmk/c12, [c2's range]}).
    fn nmk_env_need_of(
        &self,
        index: usize,
        agent: &str,
        change_id: &str,
        rev: &str,
    ) -> Result<(String, Need), String> {
        let change = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .ok_or("unknown change")?;
        if rev != "HEAD" {
            return Ok((rev.to_owned(), Need::Rev(rev.to_owned())));
        }
        let branch = change
            .branches
            .get(agent)
            .ok_or("this assignment has no branch yet; wait for its worktree")?;
        let trunk = change
            .base
            .as_ref()
            .map(|base| base.branch.clone())
            .ok_or("this assignment has no target branch yet; wait for its worktree")?;
        let head = format!("refs/heads/{branch}");
        Ok((
            head.clone(),
            Need::Change {
                trunk,
                head,
                prereqs: self.nmk_prereq_ranges(index, change_id),
            },
        ))
    }

    /// The K's active assignment and plan, for env commands. Example: k5 on c12 plan 0 ->
    /// ("c12", 0); a K without work -> Err.
    fn nmk_env_assignment(&self, index: usize, actor: &str) -> Result<(String, u64), String> {
        if NmkRole::of(actor) != Some(NmkRole::K) {
            return Err("env need / set / release are a K's commands".into());
        }
        let state = &self.slots[index].data.nmk;
        let change = state
            .active_assignment(actor)
            .ok_or("you have no assignment to use a test machine for")?;
        Ok((change.to_owned(), state.changes[change].plan_round()))
    }

    /// `env [MACHINE]`: machines, their components (maintainer, commit last seen, probe), who
    /// uses or waits, variable names, and the progress lines. Example: `env lab1` ->
    /// {"machines": {"lab1": {...}}, "lines": ["lab1 · svc 3f2a1b4 · 已就绪 · k5 在用"]}.
    pub(super) fn nmk_env_show(&self, index: usize, machine: Option<&str>) -> Reply {
        let state = &self.slots[index].data.nmk;
        let now = crate::file_sink::now_ms();
        let machines: serde_json::Map<String, Value> = state
            .envs
            .machines
            .iter()
            .filter(|(name, _)| machine.is_none_or(|wanted| wanted == name.as_str()))
            .map(|(name, m)| {
                let components: serde_json::Map<String, Value> = m
                    .components
                    .iter()
                    .map(|(component, deployed)| {
                        (
                            component.clone(),
                            json!({"repo": deployed.repo, "maintainer": deployed.maintainer,
                                "maintainer_active": crate::nmk_env::maintainer_active(state, &deployed.maintainer),
                                "commit": deployed.seen.commit, "dirty": deployed.seen.dirty,
                                "probe": deployed.probe}),
                        )
                    })
                    .collect();
                (
                    name.clone(),
                    json!({"components": components, "uses": m.uses,
                        "vars": m.vars.keys().collect::<Vec<_>>()}),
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
                "next": format!("gsdv 还不知道 {wanted}：部署后 `env set {wanted} <组件>@HEAD --probe '<只读命令>'` 登记（之后你维护它）")}));
        }
        Ok(json!({"machines": machines, "lines": lines}))
    }

    /// `env need MACHINE [COMPONENT⊇REV]... [--alone]`: wants on components another K maintains
    /// are looked at in the background; components nobody maintains (or whose maintainer is not
    /// at work, or that the K maintains) are the K's own to deploy.
    /// Example: k5 `env need lab1 svc⊇HEAD`, svc maintained by k1 -> Env (look at lab1 svc).
    pub(super) fn nmk_env_need(
        &mut self,
        index: usize,
        actor: &str,
        machine: &str,
        wants: Vec<(String, String)>,
        alone: bool,
    ) -> Result<Handled, String> {
        let (change, plan) = self.nmk_env_assignment(index, actor)?;
        let state = &self.slots[index].data.nmk;
        let components = state
            .envs
            .machines
            .get(machine)
            .map(|m| m.components.clone())
            .unwrap_or_default();
        let mut checks = Vec::new();
        let mut own = Vec::new();
        for (component, rev) in wants {
            let deployed = components.get(&component).filter(|deployed| {
                deployed.maintainer != actor
                    && crate::nmk_env::maintainer_active(state, &deployed.maintainer)
            });
            let Some(deployed) = deployed else {
                own.push(component);
                continue;
            };
            let repo_rel = self
                .nmk_change_repo(index, &state.changes[&change])
                .map(Path::to_path_buf);
            let (spec, need) = if repo_rel.as_deref() == Some(deployed.repo.as_path()) {
                self.nmk_env_need_of(index, actor, &change, &rev)?
            } else if rev == "HEAD" {
                return Err(format!(
                    "{machine} 上的 {component} 来自仓库 {}，不是你这个变更的仓库：HEAD 只能指你自己的分支，写那个仓库里的提交号",
                    deployed.repo.display()
                ));
            } else {
                (rev.clone(), Need::Rev(rev.clone()))
            };
            checks.push(WantCheck {
                component,
                rev,
                spec,
                repo: self.nmk_repo_path(index, &deployed.repo),
                probe: deployed.probe.clone(),
                need,
            });
        }
        Ok(Handled::Env(
            self.slots[index].data.path.clone(),
            EnvBegin {
                actor: actor.to_owned(),
                machine: machine.to_owned(),
                op: EnvOp::Need {
                    change,
                    plan,
                    exclusive: alone,
                    checks,
                    own,
                },
            },
        ))
    }

    /// `env set MACHINE [COMPONENT@REV --probe CMD] [KEY=VALUE]...`: variables apply at once; a
    /// deploy is looked at in the background (the probe must see what is declared). A component
    /// another K maintains and is at work on is refused.
    /// Example: k1 `env set lab1 svc@HEAD --probe 'cat /opt/svc/REV'` -> Env (probe lab1 svc).
    pub(super) fn nmk_env_set(
        &mut self,
        index: usize,
        actor: &str,
        machine: &str,
        deployed: Option<(String, String)>,
        probe: Option<String>,
        vars: Vec<(String, String)>,
    ) -> Result<Handled, String> {
        let (change, _) = self.nmk_env_assignment(index, actor)?;
        if !vars.is_empty() {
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
            nmk_journal::record(
                &path,
                NmkEvent::Env,
                json!({"op": "vars", "machine": machine, "by": actor,
                    "keys": vars.iter().map(|(key, _)| key).collect::<Vec<_>>()}),
            );
            self.mark_workspace_store_dirty();
        }
        let Some((component, rev)) = deployed else {
            if probe.is_some() {
                return Err("--probe goes with COMPONENT@REV".into());
            }
            return Ok(Handled::Now(Ok(
                json!({"machine": machine, "vars": vars.iter().map(|(key, _)| key).collect::<Vec<_>>()}),
            )));
        };
        let state = &self.slots[index].data.nmk;
        let existing = state
            .envs
            .machines
            .get(machine)
            .and_then(|m| m.components.get(&component));
        if let Some(existing) = existing
            && existing.maintainer != actor
            && crate::nmk_env::maintainer_active(state, &existing.maintainer)
        {
            return Err(format!(
                "{machine} 上的 {component} 由 {} 维护，只有它登记部署：`env need {machine} {component}⊇HEAD` 会把部署请求交给它",
                existing.maintainer
            ));
        }
        let repo_rel = match existing {
            Some(existing) => existing.repo.clone(),
            None => self
                .nmk_change_repo(index, &state.changes[&change])
                .map(Path::to_path_buf)
                .ok_or("your change has no repository yet; wait for its worktree")?,
        };
        let probe = probe
            .or_else(|| existing.map(|existing| existing.probe.clone()))
            .ok_or_else(|| {
                format!("第一次登记 {machine} 上的 {component} 要带 --probe '<只读命令，打印部署的提交号>'")
            })?;
        let spec = if rev == "HEAD" {
            let branch = state.changes[&change]
                .branches
                .get(actor)
                .ok_or("this assignment has no branch yet")?;
            format!("refs/heads/{branch}")
        } else {
            rev.clone()
        };
        // Every want on this component is checked against the new build.
        let mut rechecks = Vec::new();
        let uses: Vec<NmkEnvUse> = state
            .envs
            .machines
            .get(machine)
            .map(|m| m.uses.clone())
            .unwrap_or_default();
        for used in uses {
            for want in used.wants.iter().filter(|want| want.component == component) {
                let need = if want.rev == "HEAD" {
                    self.nmk_env_need_of(index, &used.agent, &used.change, "HEAD")
                        .map(|(_, need)| need)
                } else {
                    Ok(Need::Rev(want.commit.clone()))
                };
                if let Ok(need) = need {
                    rechecks.push(Recheck {
                        agent: used.agent.clone(),
                        change: used.change.clone(),
                        need,
                    });
                }
            }
        }
        Ok(Handled::Env(
            self.slots[index].data.path.clone(),
            EnvBegin {
                actor: actor.to_owned(),
                machine: machine.to_owned(),
                op: EnvOp::Set {
                    change,
                    component,
                    repo: self.nmk_repo_path(index, &repo_rel),
                    repo_rel,
                    spec,
                    probe,
                    rechecks,
                },
            },
        ))
    }

    /// `env release MACHINE`: the K stops using it; waiting uses may be granted.
    /// Example: k3 `env release lab1` (alone) -> k5 waiting behind it is released.
    pub(super) fn nmk_env_release(&mut self, index: usize, actor: &str, machine: &str) -> Reply {
        let path = self.slots[index].data.path.clone();
        let removed = self.slots[index]
            .data
            .nmk
            .envs
            .machines
            .get_mut(machine)
            .map(|m| {
                let before = m.uses.len();
                m.uses.retain(|used| used.agent != actor);
                before != m.uses.len()
            })
            .unwrap_or(false);
        if removed {
            nmk_journal::record(
                &path,
                NmkEvent::Env,
                json!({"op": "release", "machine": machine, "agent": actor}),
            );
            self.mark_workspace_store_dirty();
            self.mark_nmk_topology_dirty(index);
            self.nmk_env_settle(index);
        }
        Ok(json!({"machine": machine, "released": removed}))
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
            let outcome = look(&begin).await;
            let done = EnvDone {
                path,
                begin,
                command,
                reply,
                outcome,
            };
            (tx)(RuntimeEvent::EnvChecked(Box::new(done)));
        });
    }

    /// Apply a finished look and answer the K (journaled like any command).
    pub(super) fn nmk_env_checked(&mut self, done: EnvDone) {
        let EnvDone {
            path,
            begin,
            command,
            reply,
            outcome,
        } = done;
        let result = match self.slot_index_by_path(&path) {
            None => Err("workspace closed before completion".to_owned()),
            Some(index) => outcome.and_then(|seen| self.nmk_env_apply(index, begin, seen)),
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

    /// Record what probes saw on machines (the machine lines show it).
    /// Example: [("lab1", "svc", 283ba1b2…)] -> lab1's svc seen at 283ba1b2.
    pub(super) fn nmk_env_seen(&mut self, index: usize, seen: &[(String, String, NmkFingerprint)]) {
        let envs = &mut self.slots[index].data.nmk.envs;
        for (machine, component, print) in seen {
            if let Some(deployed) = envs
                .machines
                .get_mut(machine)
                .and_then(|m| m.components.get_mut(component))
            {
                deployed.seen = print.clone();
            }
        }
        if !seen.is_empty() {
            self.mark_workspace_store_dirty();
        }
    }

    /// The drain half of an env command.
    fn nmk_env_apply(&mut self, index: usize, begin: EnvBegin, seen: EnvSeen) -> Reply {
        let EnvBegin { actor, machine, op } = begin;
        let path = self.slots[index].data.path.clone();
        match (op, seen) {
            (
                EnvOp::Need {
                    change,
                    plan,
                    exclusive,
                    own,
                    ..
                },
                EnvSeen::Need(wants),
            ) => {
                let (current, current_plan) = self.nmk_env_assignment(index, &actor)?;
                if current != change || current_plan != plan {
                    return Err(
                        "your assignment moved while the machine was looked at; run env need again"
                            .into(),
                    );
                }
                let seen: Vec<(String, String, NmkFingerprint)> = wants
                    .iter()
                    .filter_map(|want| {
                        Some((machine.clone(), want.component.clone(), want.seen.clone()?))
                    })
                    .collect();
                self.nmk_env_seen(index, &seen);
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
                    .find(|used| used.agent == actor && used.change == change)
                    .map_or(now, |used| used.since);
                entry.uses.retain(|used| used.agent != actor);
                entry.uses.push(NmkEnvUse {
                    agent: actor.clone(),
                    change: change.clone(),
                    plan,
                    exclusive,
                    wants: wants
                        .iter()
                        .map(|want| NmkWant {
                            component: want.component.clone(),
                            rev: want.rev.clone(),
                            commit: want.commit.clone(),
                            met: want.met,
                        })
                        .collect(),
                    granted: false,
                    since,
                });
                nmk_journal::record(
                    &path,
                    NmkEvent::Env,
                    json!({"op": "need", "machine": machine, "agent": actor, "change": change,
                        "exclusive": exclusive, "own": own,
                        "wants": wants.iter().map(|want| json!({"component": want.component,
                            "rev": want.rev, "commit": want.commit, "met": want.met})).collect::<Vec<_>>()}),
                );
                self.mark_workspace_store_dirty();
                self.mark_nmk_topology_dirty(index);
                self.nmk_env_settle(index);
                let deploy_yourself = (!own.is_empty()).then(|| {
                    format!(
                        "{} 没有在做事的维护方：你来部署，部署后 `env set {machine} <组件>@HEAD --probe '<只读命令>'`，之后由你维护",
                        own.join("、")
                    )
                });
                let granted = self.slots[index]
                    .data
                    .nmk
                    .envs
                    .machines
                    .get(&machine)
                    .and_then(|m| m.uses.iter().find(|used| used.agent == actor))
                    .is_some_and(|used| used.granted);
                if granted {
                    return Ok(json!({"machine": machine, "granted": true,
                        "exclusive": exclusive, "deploy_yourself": deploy_yourself}));
                }
                // Wait (like `depend`): the hold is released once the use is granted.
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
                // The deploy request goes to each maintainer of an unmet want, once.
                let mut asked = Vec::new();
                for want in wants.iter().filter(|want| !want.met) {
                    let Some(maintainer) = self.slots[index]
                        .data
                        .nmk
                        .envs
                        .machines
                        .get(&machine)
                        .and_then(|m| m.components.get(&want.component))
                        .map(|deployed| deployed.maintainer.clone())
                    else {
                        continue;
                    };
                    let text = format!(
                        "[部署请求] {actor}（{change}）要用 {machine}，需要 {} 包含 {}（{}）。现在：{}。你维护 {machine} 的 {}：部署一个包含它的构建（几个分支同时要时可合成联合候选，提交后再部署），然后 `env set {machine} {}@<提交> --probe '<只读命令>'`；gsdv 探测后放行包含得上的等待者。",
                        want.component,
                        want.rev,
                        crate::nmk_env::short(&want.commit),
                        want.why.clone().unwrap_or_default(),
                        want.component,
                        want.component,
                    );
                    self.nmk_notify(index, &maintainer, None, MailEntry::new(None, text));
                    asked.push(maintainer);
                }
                asked.sort();
                asked.dedup();
                let why: Vec<String> = wants.iter().filter_map(|want| want.why.clone()).collect();
                Ok(json!({"machine": machine, "waiting": true, "why": why,
                    "deploy_requested_from": asked, "deploy_yourself": deploy_yourself,
                    "next": "End this turn. gsdv releases you once the machine holds what you need (your worktree may be given to another K meanwhile)."}))
            }
            (
                EnvOp::Set {
                    change,
                    component,
                    repo_rel,
                    probe,
                    ..
                },
                EnvSeen::Set { seen, rechecks },
            ) => {
                let state = &self.slots[index].data.nmk;
                if let Some(existing) = state
                    .envs
                    .machines
                    .get(&machine)
                    .and_then(|m| m.components.get(&component))
                    && existing.maintainer != actor
                    && crate::nmk_env::maintainer_active(state, &existing.maintainer)
                {
                    return Err(format!(
                        "{machine} 上的 {component} 由 {} 维护",
                        existing.maintainer
                    ));
                }
                let old = state
                    .envs
                    .machines
                    .get(&machine)
                    .and_then(|m| m.components.get(&component))
                    .map(|deployed| deployed.seen.commit.clone());
                let entry = self.slots[index]
                    .data
                    .nmk
                    .envs
                    .machines
                    .entry(machine.clone())
                    .or_default();
                entry.components.insert(
                    component.clone(),
                    NmkComponent {
                        repo: repo_rel,
                        maintainer: actor.clone(),
                        change,
                        probe,
                        seen: seen.clone(),
                    },
                );
                // Each want on the component now holds or not; a granted use that held it and
                // no longer does is told (the deploy is not undone, nothing is invalidated).
                let mut affected = Vec::new();
                for (agent, change, met) in &rechecks {
                    for used in entry
                        .uses
                        .iter_mut()
                        .filter(|used| used.agent == *agent && used.change == *change)
                    {
                        for want in used.wants.iter_mut().filter(|w| w.component == component) {
                            if want.met && !met && used.granted {
                                affected.push((agent.clone(), change.clone(), used.plan));
                            }
                            want.met = *met;
                        }
                    }
                }
                affected.sort();
                affected.dedup();
                nmk_journal::record(
                    &path,
                    NmkEvent::Env,
                    json!({"op": "set", "machine": machine, "component": component,
                        "commit": seen.commit, "old": old, "by": actor,
                        "affected": affected.iter().map(|(agent, _, _)| agent).collect::<Vec<_>>()}),
                );
                self.mark_workspace_store_dirty();
                self.mark_nmk_topology_dirty(index);
                for (agent, change, plan) in &affected {
                    let text = format!(
                        "{actor} 把 {machine} 上的 {component} 重新部署为 {}，它不再包含你（{change}）需要的改动。之前在旧构建上取得的证据仍然有效；还要在 {machine} 上验的话 `env need {machine} {component}⊇HEAD`。",
                        crate::nmk_env::short(&seen.commit)
                    );
                    self.nmk_notify(
                        index,
                        agent,
                        None,
                        MailEntry::new(Some((change, *plan)), text),
                    );
                }
                let granted = self.nmk_env_settle(index);
                Ok(json!({"machine": machine, "component": component,
                    "commit": seen.commit, "maintainer": actor,
                    "released": granted, "notified": affected.iter().map(|(agent, _, _)| agent).collect::<Vec<_>>()}))
            }
            _ => Err("internal: env look does not match its command".into()),
        }
    }

    /// Drop uses whose work is over, hand components whose maintainer is no longer at work back
    /// to the Ks waiting on them (they deploy themselves), grant waiting uses, and release the
    /// holds of the granted ones. Returns the Ks released. Called whenever work moves (a
    /// delivery, a landing, a queue advance) and after every env command.
    /// Example: k1 deployed lab1 svc holding k5's branch -> ["k5"], k5 hears it may go on.
    pub(super) fn nmk_env_settle(&mut self, index: usize) -> Vec<String> {
        let state = &self.slots[index].data.nmk;
        if state.envs.machines.is_empty() {
            return Vec::new();
        }
        // Wants waiting on a maintainer that is not at work: the waiter deploys itself.
        let mut vacant: Vec<(String, String, String, String)> = Vec::new();
        for (name, machine) in &state.envs.machines {
            for used in machine.uses.iter().filter(|used| !used.granted) {
                for want in used.wants.iter().filter(|want| !want.met) {
                    if let Some(deployed) = machine.components.get(&want.component)
                        && !crate::nmk_env::maintainer_active(state, &deployed.maintainer)
                    {
                        vacant.push((
                            name.clone(),
                            used.agent.clone(),
                            want.component.clone(),
                            deployed.maintainer.clone(),
                        ));
                    }
                }
            }
        }
        let state = &mut self.slots[index].data.nmk;
        for (name, agent, component, _) in &vacant {
            if let Some(used) = state
                .envs
                .machines
                .get_mut(name)
                .and_then(|m| m.uses.iter_mut().find(|used| used.agent == *agent))
            {
                used.wants.retain(|want| want.component != *component);
            }
        }
        let before = state.envs.clone();
        let granted = crate::nmk_env::settle(state);
        let changed = before != state.envs;
        // A waiting use dropped because its work is over: its hold (if any) is not waiting any more.
        let dropped: Vec<(String, String)> = before
            .machines
            .iter()
            .flat_map(|(name, machine)| {
                machine
                    .uses
                    .iter()
                    .filter(|used| !used.granted)
                    .map(move |used| (name.clone(), used.agent.clone()))
            })
            .filter(|(name, agent)| {
                !state
                    .envs
                    .machines
                    .get(name)
                    .is_some_and(|m| m.uses.iter().any(|used| used.agent == *agent))
            })
            .collect();
        if changed {
            self.mark_workspace_store_dirty();
            self.mark_nmk_topology_dirty(index);
        }
        let path = self.slots[index].data.path.clone();
        for (name, agent, component, maintainer) in &vacant {
            nmk_journal::record(
                &path,
                NmkEvent::Env,
                json!({"op": "vacant", "machine": name, "component": component,
                    "maintainer": maintainer, "agent": agent}),
            );
            let text = format!(
                "{name} 上 {component} 的维护方 {maintainer} 现在没有在做的工作：由你来部署，部署后 `env set {name} {component}@HEAD --probe '<只读命令>'`（之后由你维护）。"
            );
            let scope = self.slots[index]
                .data
                .nmk
                .active_assignment(agent)
                .map(str::to_owned)
                .and_then(|change| {
                    let plan = self.slots[index]
                        .data
                        .nmk
                        .changes
                        .get(&change)?
                        .plan_round();
                    Some((change, plan))
                });
            self.nmk_notify(
                index,
                agent,
                None,
                MailEntry::new(scope.as_ref().map(|(c, p)| (c.as_str(), *p)), text),
            );
        }
        let mut released = Vec::new();
        for (machine, agent) in granted {
            nmk_journal::record(
                &path,
                NmkEvent::Env,
                json!({"op": "granted", "machine": machine, "agent": agent}),
            );
            let why = format!("{machine} 已就绪，可以用了");
            self.nmk_release_env(index, &machine, &agent, &why);
            released.push(agent);
        }
        for (machine, agent) in dropped {
            self.nmk_release_env(index, &machine, &agent, &format!("{machine} 的使用已结束"));
        }
        released
    }
}
