//! The test environment object (verification v2): machines named in the documents' `## 测试环境`
//! (any name a K uses, e.g. "lab1" or ".69"), the components deployed on each, every component
//! with one maintainer (the K that first recorded a deploy of it, until it has no work), what Ks
//! need on a machine (shared or exclusive use, components that must hold their change) and the
//! machine variables `--cmd` cases run with.
//!
//! What is on a machine is never taken from a K's word: each component carries a read-only probe
//! command its maintainer registered, and gsdv runs it whenever it checks the machine
//! ([`look`]). Whether a build holds a change is decided by content ([`crate::nmk_patch`]).
//! Writers: `env set` (components, variables), `env need` / `env release` (uses), the env
//! check results (a want's `met`, a component's `seen`) and [`settle`] (dropping uses whose
//! work is over, granting waiting ones). Each field has exactly one of them.
use crate::nmk_model::NmkState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Default time a probe may take, e.g. an ssh `cat` of a version file.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// Hex digits of a commit shown on a machine line, e.g. "3f2a1b4".
const SHORT: usize = 7;

/// Every machine gsdv knows of, by name, e.g. {"lab1": …, "lab2": …}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkEnvs {
    /// Machines by name, e.g. "lab1".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub machines: BTreeMap<String, NmkMachine>,
}

/// One test machine, e.g. lab1 with svc and web deployed, k5 and k7 using it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkMachine {
    /// Deployed components by name, e.g. "svc".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, NmkComponent>,
    /// Variables `--cmd` cases get, e.g. {"LAB1_URL": "http://10.0.0.5"}.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, String>,
    /// Who uses or waits for the machine, in request order (FIFO).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<NmkEnvUse>,
}

/// One deployed component, e.g. svc on lab1 maintained by k1, probed with `cat /opt/svc/REV`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkComponent {
    /// Repository the component is built from (workspace-relative), e.g. "svc".
    pub repo: PathBuf,
    /// The K that deploys it; deploy requests are routed to it, e.g. "k1".
    pub maintainer: String,
    /// The change its maintainer worked on when it recorded the deploy, e.g. "c3".
    pub change: String,
    /// Read-only shell command printing the deployed commit (`-dirty` suffix for a build with
    /// uncommitted edits), e.g. "ssh lab1 cat /opt/svc/REV".
    pub probe: String,
    /// What the probe saw at its last run.
    pub seen: NmkFingerprint,
}

/// What a probe saw, e.g. 283ba1b2… clean at 12:02.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkFingerprint {
    /// Full commit in the component's repository, e.g. "283ba1b2…".
    pub commit: String,
    /// The build carries uncommitted edits: it holds no commit for sure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dirty: bool,
    /// Unix milliseconds of the probe run.
    pub at: u64,
}

/// A K's use of a machine, e.g. k5 on c12 plan 0, shared, needing svc ⊇ HEAD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkEnvUse {
    /// The K, e.g. "k5".
    pub agent: String,
    /// Its change, e.g. "c12".
    pub change: String,
    /// Its plan, e.g. 0.
    pub plan: u64,
    /// Sole use (reboot, global configuration); others wait while it is held.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exclusive: bool,
    /// Components that must hold something, e.g. [svc ⊇ HEAD].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wants: Vec<NmkWant>,
    /// The K may use the machine now; written only by [`settle`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub granted: bool,
    /// Unix milliseconds of the request.
    pub since: u64,
}

/// A component requirement of a use, e.g. svc ⊇ HEAD (9eba316) not met yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkWant {
    /// Component name, e.g. "svc".
    pub component: String,
    /// As the K wrote it, e.g. "HEAD" or "4905c24".
    pub rev: String,
    /// Commit it named when it was asked for, e.g. "9eba316…".
    pub commit: String,
    /// The component's current build holds it; written only by env check results.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub met: bool,
}

impl NmkWant {
    /// How the want reads, e.g. "svc⊇HEAD".
    pub fn label(&self) -> String {
        format!("{}⊇{}", self.component, self.rev)
    }
}

/// Whether a use still belongs to live work: its K still holds that change on that plan and
/// has not delivered it. Example: k5 on c12 plan 0, k5 delivered c12 -> false; c12 amended to
/// plan 1 -> false; still developing -> true.
pub fn use_current(state: &NmkState, used: &NmkEnvUse) -> bool {
    state.changes.get(&used.change).is_some_and(|change| {
        change.plan_round() == used.plan && change.worker_has_open_assignment(&used.agent)
    })
}

/// Whether a component's maintainer is still at work: it has an open assignment, is not parked
/// or tripped, and is not waiting without a worktree (it could not deploy). A component whose
/// maintainer is not at work is free: the next K that records a deploy of it maintains it.
/// Example: k1 developing c3 -> true; c3 landed, k1 idle -> false.
pub fn maintainer_active(state: &NmkState, maintainer: &str) -> bool {
    state.active_assignment(maintainer).is_some()
        && state.workers.get(maintainer).is_some_and(|k| !k.parked)
        && !state.unhealthy.contains_key(maintainer)
        && (state.worktrees.contains_key(maintainer)
            || !crate::nmk_scheduler::worker_held(state, maintainer))
}

/// Drop uses whose work is over, then grant waiting uses in request order: one whose wants are
/// all met gets the machine unless an exclusive use holds it, or it is exclusive and anyone
/// holds it. The one writer of [`NmkEnvUse::granted`]. Returns the (machine, agent) pairs
/// granted now. Example: k5 waiting for svc ⊇ HEAD, its want just met, nobody exclusive ->
/// [("lab1", "k5")].
pub fn settle(state: &mut NmkState) -> Vec<(String, String)> {
    let stale: Vec<(String, usize)> = state
        .envs
        .machines
        .iter()
        .flat_map(|(name, machine)| {
            machine
                .uses
                .iter()
                .enumerate()
                .filter(|(_, used)| !use_current(state, used))
                .map(move |(at, _)| (name.clone(), at))
        })
        .collect();
    for (name, at) in stale.into_iter().rev() {
        if let Some(machine) = state.envs.machines.get_mut(&name) {
            machine.uses.remove(at);
        }
    }
    let mut granted = Vec::new();
    for (name, machine) in &mut state.envs.machines {
        for at in 0..machine.uses.len() {
            let used = &machine.uses[at];
            if used.granted || !used.wants.iter().all(|want| want.met) {
                continue;
            }
            let others = machine
                .uses
                .iter()
                .enumerate()
                .filter(|(other, held)| *other != at && held.granted);
            let free = if used.exclusive {
                others.count() == 0
            } else {
                !others.into_iter().any(|(_, held)| held.exclusive)
            };
            if free {
                machine.uses[at].granted = true;
                granted.push((name.clone(), machine.uses[at].agent.clone()));
            }
        }
    }
    granted
}

/// Whether `agent` still waits for `machine` (a hold's env target): it has a use there that is
/// not granted. Example: k5 waiting for svc on lab1 -> true; granted or released -> false.
pub fn waits(state: &NmkState, machine: &str, agent: &str) -> bool {
    state
        .envs
        .machines
        .get(machine)
        .is_some_and(|m| m.uses.iter().any(|u| u.agent == agent && !u.granted))
}

/// Where a machine stands for the progress view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum MachineState {
    /// Nobody waits; these Ks use it, e.g. ["k5", "k7"].
    Ready {
        /// Ks holding a granted use.
        users: Vec<String>,
    },
    /// Ks wait for a deploy by these maintainers, e.g. by ["k9"] for 12 minutes, 2 waiting.
    Preparing {
        /// Maintainers of the components the waiters need.
        by: Vec<String>,
        /// Whole minutes since the oldest waiter asked.
        minutes: u64,
        /// Ks waiting.
        blocking: usize,
    },
    /// Ks wait only for the exclusive use of these Ks to end, e.g. k3 alone, 1 waiting.
    Exclusive {
        /// Ks holding the machine.
        holders: Vec<String>,
        /// Whole minutes since the oldest waiter asked.
        minutes: u64,
        /// Ks waiting.
        blocking: usize,
    },
}

/// One machine of the progress view, e.g. lab1 · svc 3f2a1b4 · 已就绪 · k5、k7 在用.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MachineLine {
    /// Machine name, e.g. "lab1".
    pub machine: String,
    /// Components with the short commit their probe last saw, e.g. [("svc", "3f2a1b4")].
    pub components: Vec<(String, String)>,
    /// Who uses or waits.
    #[serde(flatten)]
    pub state: MachineState,
}

/// Every machine with something deployed or someone on it, in name order, at `now` (unix ms).
/// Example: lab1 with svc 3f2a1b4 and k5 waiting for k9's deploy since 12 minutes ->
/// [lab1 · Preparing {by: [k9], minutes: 12, blocking: 1}].
pub fn machine_lines(state: &NmkState, now: u64) -> Vec<MachineLine> {
    state
        .envs
        .machines
        .iter()
        .filter(|(_, machine)| !machine.components.is_empty() || !machine.uses.is_empty())
        .map(|(name, machine)| {
            let components = machine
                .components
                .iter()
                .map(|(component, deployed)| {
                    let mut short: String = deployed.seen.commit.chars().take(SHORT).collect();
                    if deployed.seen.dirty {
                        short.push_str("-dirty");
                    }
                    (component.clone(), short)
                })
                .collect();
            let waiting: Vec<&NmkEnvUse> =
                machine.uses.iter().filter(|used| !used.granted).collect();
            let users: Vec<String> = machine
                .uses
                .iter()
                .filter(|used| used.granted)
                .map(|used| used.agent.clone())
                .collect();
            let minutes = waiting
                .iter()
                .map(|used| used.since)
                .min()
                .map_or(0, |since| now.saturating_sub(since) / 60_000);
            let mut by: Vec<String> = waiting
                .iter()
                .flat_map(|used| used.wants.iter().filter(|want| !want.met))
                .filter_map(|want| machine.components.get(&want.component))
                .map(|deployed| deployed.maintainer.clone())
                .collect();
            by.sort();
            by.dedup();
            let unmet = waiting
                .iter()
                .any(|used| used.wants.iter().any(|want| !want.met));
            let state = if waiting.is_empty() {
                MachineState::Ready { users }
            } else if unmet {
                MachineState::Preparing {
                    by,
                    minutes,
                    blocking: waiting.len(),
                }
            } else {
                MachineState::Exclusive {
                    holders: users,
                    minutes,
                    blocking: waiting.len(),
                }
            };
            MachineLine {
                machine: name.clone(),
                components,
                state,
            }
        })
        .collect()
}

impl MachineLine {
    /// The line in the user's words. Examples: "lab1 · svc 3f2a1b4 · 已就绪 · k5、k7 在用";
    /// "lab1 · svc 3f2a1b4 · 准备中 by k9 · 已 12 分钟 · 挡住 2 个".
    pub fn text(&self, language: crate::data::AppLanguage) -> String {
        format!("{} · {}", self.head(), self.status(language))
    }

    /// The machine and what is deployed. Example: "lab1 · svc 3f2a1b4、web 77aa01c".
    pub fn head(&self) -> String {
        if self.components.is_empty() {
            return self.machine.clone();
        }
        let components = self
            .components
            .iter()
            .map(|(name, short)| format!("{name} {short}"))
            .collect::<Vec<_>>()
            .join("、");
        format!("{} · {components}", self.machine)
    }

    /// Who uses or waits. Examples: (Chinese) "已就绪 · k5、k7 在用"; "准备中 by k9 · 已 12 分钟 ·
    /// 挡住 2 个"; "k3 独占 · 已 2 分钟 · 挡住 1 个".
    pub fn status(&self, language: crate::data::AppLanguage) -> String {
        let with = |source: &'static str, key: &'static str, value: String| {
            crate::i18n::text_with_arg(language, source, key, value)
        };
        let mut parts = Vec::new();
        let stuck = |minutes: u64, blocking: usize| {
            let span = crate::nmk_replies::span_text(language, minutes);
            [
                with("for {age}", "{age}", span),
                with("blocks {count}", "{count}", blocking.to_string()),
            ]
        };
        match &self.state {
            MachineState::Ready { users } => {
                parts.push(crate::i18n::text(language, "Ready").to_owned());
                if !users.is_empty() {
                    parts.push(with("{agents} using", "{agents}", users.join("、")));
                }
            }
            MachineState::Preparing {
                by,
                minutes,
                blocking,
            } => {
                let who = if by.is_empty() {
                    crate::i18n::text(language, "Preparing").to_owned()
                } else {
                    with("Preparing by {agents}", "{agents}", by.join("、"))
                };
                parts.push(who);
                parts.extend(stuck(*minutes, *blocking));
            }
            MachineState::Exclusive {
                holders,
                minutes,
                blocking,
            } => {
                parts.push(with("{agents} alone", "{agents}", holders.join("、")));
                parts.extend(stuck(*minutes, *blocking));
            }
        }
        parts.join(" · ")
    }

    /// Whether the line reads as a wait (someone is blocked), e.g. for a warning color.
    pub fn waiting(&self) -> bool {
        !matches!(self.state, MachineState::Ready { .. })
    }
}

/// The commit and dirty mark a probe printed: the first word of its first non-empty line, a
/// `-dirty` suffix (or a second word `dirty`) marking uncommitted edits.
/// Example: "283ba1b2-dirty\n" -> Some(("283ba1b2", true)); "v=9eba316 dirty" -> Some(("v=9eba316",
/// true)); "" -> None.
pub fn parse_probe(output: &str) -> Option<(String, bool)> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let dirty_word = words.next() == Some("dirty");
    match first.strip_suffix("-dirty") {
        Some(commit) => Some((commit.to_owned(), true)),
        None => Some((first.to_owned(), dirty_word)),
    }
}

/// Run a component's probe in its repository and resolve what it printed to a commit there.
/// Errors are the K's words for why the machine could not be read.
/// Example: (svc, "cat /opt/svc/REV") printing "9eba316" -> Ok({commit: "9eba316…", dirty:
/// false}); a probe that exits 1 -> Err("探测命令失败（退出 1）：…").
pub async fn look(repo: &Path, probe: &str) -> Result<NmkFingerprint, String> {
    let timeout = std::env::var("GSDV_NMK_PROBE_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or(PROBE_TIMEOUT, Duration::from_secs);
    let mut command = tokio::process::Command::new("sh");
    command
        .args(["-c", probe])
        .current_dir(repo)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = match tokio::time::timeout(timeout, command.output()).await {
        Err(_) => return Err(format!("探测命令超过 {} 秒没有结束", timeout.as_secs())),
        Ok(Err(error)) => return Err(format!("探测命令无法启动：{error}")),
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "探测命令失败（{}）：{}",
            output.status,
            stderr.trim().lines().last().unwrap_or_default()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let (rev, dirty) = parse_probe(&stdout).ok_or("探测命令没有输出提交号")?;
    let spec = format!("{rev}^{{commit}}");
    let commit =
        match crate::nmk_git::git_exit(repo, &["rev-parse", "--verify", "-q", &spec], &[]).await {
            Ok((true, out, _)) => out.trim().to_owned(),
            _ => return Err(format!("探测输出的 {rev} 不是仓库里的提交")),
        };
    Ok(NmkFingerprint {
        commit,
        dirty,
        at: crate::file_sink::now_ms(),
    })
}

/// A short commit for messages, e.g. "283ba1b2c3…" -> "283ba1b2".
pub fn short(commit: &str) -> &str {
    &commit[..commit.len().min(8)]
}

/// Why a build does not hold a requirement and what to do, for a K.
/// Example: ("lab1", "svc", "283ba1b2…", ["storage/paths.rs", "a.rs", "b.rs"]) ->
/// "lab1 上的 svc 是 283ba1b2，缺 3 个文件的改动（storage/paths.rs 等）：`env need lab1 svc⊇HEAD`".
pub fn missing_text(machine: &str, component: &str, commit: &str, files: &[String]) -> String {
    let sample = match files {
        [] => String::new(),
        [one] => format!("（{one}）"),
        [first, ..] => format!("（{first} 等）"),
    };
    format!(
        "{machine} 上的 {component} 是 {}，缺 {} 个文件的改动{sample}：`env need {machine} {component}⊇HEAD`",
        short(commit),
        files.len().max(1)
    )
}
