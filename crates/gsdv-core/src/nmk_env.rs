//! The test environment object (verification v2): gsdv owns the test machines. A machine is a name
//! from the documents' `## 测试环境` (or any name a K uses, e.g. "lab1"); each component on it was
//! registered by some K with two commands: how to deploy a build (it runs in a gsdv checkout of the
//! build; `{rev}` is its commit) and a read-only probe that succeeds only once the component
//! serves, printing the commit it runs (deployed is not ready: the probe is the readiness check).
//! A K asks to use a machine with its candidate (`env use`); gsdv probes it, and when the build
//! does not hold the candidate it deploys one merged build for every K waiting there, under the
//! machine's lease (one deploy at a time), waits until the probe reports that build and releases
//! those whose candidate it then holds. No K waits on time itself.
//!
//! What is on a machine is never taken from a K's word: gsdv runs the probe whenever it checks
//! ([`look`]), and decides holds by content ([`crate::nmk_patch`]). Writers: `env set`
//! (components, variables), `env use` (a use), the deploy and check results (`seen`, `granted`,
//! `deploy`, `failure`) and [`settle`] (dropping uses whose work is over). Each field has exactly
//! one of them.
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

/// One test machine, e.g. lab1 with svc registered, k5 using it, a deploy for k7 running.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkMachine {
    /// Registered components by name, e.g. "svc".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, NmkComponent>,
    /// Variables `--cmd` cases and deploy commands get, e.g. {"LAB1_URL": "http://10.0.0.5"}.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, String>,
    /// Ks using or waiting for the machine, in request order (FIFO).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<NmkEnvUse>,
    /// The deploy gsdv runs on it now (the machine's lease: one at a time).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deploy: Option<NmkDeploying>,
    /// The last deploy failed and nothing has deployed since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<NmkDeployFailure>,
}

/// One registered component, e.g. svc on lab1: `make deploy LAB=lab1`, probe
/// `python3 tools/labctl.py rev lab1 svc`, registered by k3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkComponent {
    /// Repository the component is built from (workspace-relative), e.g. "svc".
    pub repo: PathBuf,
    /// Shell command deploying the build checked out in its working directory; `{rev}` is the
    /// build's commit, e.g. "make deploy LAB=lab1".
    pub deploy: String,
    /// Read-only shell command that succeeds only once the component serves, printing the
    /// commit it runs (`-dirty` suffix for a build with uncommitted edits): the readiness check
    /// gsdv waits on after a deploy, e.g. "curl -fsS $LAB1/svc/version".
    pub probe: String,
    /// The K that last registered these commands; deploy failures go to it, e.g. "k3".
    pub by: String,
    /// What the probe saw at its last run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<NmkFingerprint>,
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

/// A K's use of a machine with its candidate, e.g. k5 on c12 plan 0, waiting for a deploy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkEnvUse {
    /// The K, e.g. "k5".
    pub agent: String,
    /// Its change, e.g. "c12".
    pub change: String,
    /// Its plan, e.g. 0.
    pub plan: u64,
    /// The machine holds the K's candidate: it may verify there now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub granted: bool,
    /// Unix milliseconds of the request.
    pub since: u64,
}

/// A deploy gsdv runs, e.g. svc for c12 and c14 merged, since 12:02.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkDeploying {
    /// Repository whose components are deployed, e.g. "svc".
    pub repo: PathBuf,
    /// Changes whose branches the build merges, first the one that asked, e.g. ["c12", "c14"].
    pub changes: Vec<String>,
    /// Unix milliseconds it started.
    pub since: u64,
    /// Attempt identity; a finished deploy whose attempt no longer matches is dropped.
    pub attempt: u64,
}

/// A failed deploy, e.g. svc on lab1 failed twice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkDeployFailure {
    /// The component whose deploy or probe failed, e.g. "svc".
    pub component: String,
    /// The end of what failed, e.g. "exit status: 2: no such target".
    pub error: String,
    /// Failed deploys in a row, e.g. 2.
    pub count: u32,
    /// Unix milliseconds of the first of them.
    pub since: u64,
    /// The deploy command succeeded but the probe never reported the build in time (the
    /// service did not come up): already a long wait, so it is a stall at once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unready: bool,
}

/// Whether a use still belongs to live work: its K still holds that change on that plan and has
/// not delivered it. Example: k5 on c12 plan 0, k5 delivered c12 -> false; c12 amended to plan 1
/// -> false; still developing -> true.
pub fn use_current(state: &NmkState, used: &NmkEnvUse) -> bool {
    state.changes.get(&used.change).is_some_and(|change| {
        change.plan_round() == used.plan && change.worker_has_open_assignment(&used.agent)
    })
}

/// Drop uses whose work is over (delivered, amended, cancelled, landed): gsdv releases machines
/// by itself. Returns the (machine, agent) pairs dropped while still waiting (their holds are
/// over). Example: k5 delivered c12 while granted on lab1 -> [] (dropped, nothing waited).
pub fn settle(state: &mut NmkState) -> Vec<(String, String)> {
    let stale: Vec<(String, usize, bool)> = state
        .envs
        .machines
        .iter()
        .flat_map(|(name, machine)| {
            machine
                .uses
                .iter()
                .enumerate()
                .filter(|(_, used)| !use_current(state, used))
                .map(move |(at, used)| (name.clone(), at, used.granted))
        })
        .collect();
    let mut waiting = Vec::new();
    for (name, at, granted) in stale.into_iter().rev() {
        if let Some(machine) = state.envs.machines.get_mut(&name) {
            let used = machine.uses.remove(at);
            if !granted {
                waiting.push((name, used.agent));
            }
        }
    }
    waiting
}

/// Whether `agent` still waits for `machine` (a hold's env target): it has a use there that is not
/// granted. Example: k5 waiting for a deploy on lab1 -> true; granted or dropped -> false.
pub fn waits(state: &NmkState, machine: &str, agent: &str) -> bool {
    state
        .envs
        .machines
        .get(machine)
        .is_some_and(|m| m.uses.iter().any(|u| u.agent == agent && !u.granted))
}

/// Machines whose deploys keep failing while Ks wait, for the stall lines: (machine, the
/// failure, waiting Ks). Two failures in a row count, or one service that never came up (gsdv
/// already waited the readiness bound). Example: lab1 svc failed twice, k5 waits -> [("lab1",
/// {svc, "exit status: 2: …", count 2}, 1)]; svc not ready after 10 min -> the same at once.
pub fn failing(state: &NmkState) -> Vec<(String, NmkDeployFailure, usize)> {
    state
        .envs
        .machines
        .iter()
        .filter_map(|(name, machine)| {
            let failure = machine
                .failure
                .as_ref()
                .filter(|f| f.count >= 2 || f.unready)?;
            let waiting = machine.uses.iter().filter(|used| !used.granted).count();
            (waiting > 0 && machine.deploy.is_none())
                .then(|| (name.clone(), failure.clone(), waiting))
        })
        .collect()
}

/// Where a machine stands for the progress view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum MachineState {
    /// Nobody waits; these Ks use it, e.g. ["k5", "k7"].
    Ready {
        /// Ks whose candidate it holds.
        users: Vec<String>,
    },
    /// gsdv deploys a build for waiting Ks, e.g. for 2 minutes, 2 waiting.
    Deploying {
        /// Whole minutes since the deploy started.
        minutes: u64,
        /// Ks waiting.
        blocking: usize,
    },
    /// The last deploy failed; Ks wait until the registered commands are fixed.
    Failed {
        /// The component that failed, e.g. "svc".
        component: String,
        /// Whole minutes since the first failure in a row.
        minutes: u64,
        /// Ks waiting.
        blocking: usize,
    },
    /// Ks wait and no deploy runs yet (between a request and its deploy).
    Waiting {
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

/// Every machine with a component or someone on it, in name order, at `now` (unix ms).
/// Example: lab1 with svc 3f2a1b4 and a deploy for k5 running 2 minutes ->
/// [lab1 · Deploying {minutes: 2, blocking: 1}].
pub fn machine_lines(state: &NmkState, now: u64) -> Vec<MachineLine> {
    let minutes = |since: u64| now.saturating_sub(since) / 60_000;
    state
        .envs
        .machines
        .iter()
        .filter(|(_, machine)| !machine.components.is_empty() || !machine.uses.is_empty())
        .map(|(name, machine)| {
            let components = machine
                .components
                .iter()
                .map(|(component, registered)| {
                    let short = registered.seen.as_ref().map_or_else(
                        || "?".to_owned(),
                        |seen| {
                            let mut short: String = seen.commit.chars().take(SHORT).collect();
                            if seen.dirty {
                                short.push_str("-dirty");
                            }
                            short
                        },
                    );
                    (component.clone(), short)
                })
                .collect();
            let waiting: Vec<&NmkEnvUse> =
                machine.uses.iter().filter(|used| !used.granted).collect();
            let blocking = waiting.len();
            let state = if waiting.is_empty() {
                MachineState::Ready {
                    users: machine.uses.iter().map(|used| used.agent.clone()).collect(),
                }
            } else if let Some(deploy) = &machine.deploy {
                MachineState::Deploying {
                    minutes: minutes(deploy.since),
                    blocking,
                }
            } else if let Some(failure) = &machine.failure {
                MachineState::Failed {
                    component: failure.component.clone(),
                    minutes: minutes(failure.since),
                    blocking,
                }
            } else {
                let oldest = waiting.iter().map(|used| used.since).min().unwrap_or(now);
                MachineState::Waiting {
                    minutes: minutes(oldest),
                    blocking,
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
    /// "lab1 · svc 3f2a1b4 · 部署中 · 已 2 分钟 · 挡住 2 个".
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

    /// Who uses or waits. Examples: (Chinese) "已就绪 · k5、k7 在用"; "部署中 · 已 2 分钟 · 挡住 2 个";
    /// "部署失败（svc）· 已 5 分钟 · 挡住 1 个".
    pub fn status(&self, language: crate::data::AppLanguage) -> String {
        let with = |source: &'static str, key: &'static str, value: String| {
            crate::i18n::text_with_arg(language, source, key, value)
        };
        let stuck = |minutes: u64, blocking: usize| {
            let span = crate::nmk_replies::span_text(language, minutes);
            [
                with("for {age}", "{age}", span),
                with("blocks {count}", "{count}", blocking.to_string()),
            ]
        };
        let mut parts = Vec::new();
        match &self.state {
            MachineState::Ready { users } => {
                parts.push(crate::i18n::text(language, "Ready").to_owned());
                if !users.is_empty() {
                    parts.push(with("{agents} using", "{agents}", users.join("、")));
                }
            }
            MachineState::Deploying { minutes, blocking } => {
                parts.push(crate::i18n::text(language, "Deploying").to_owned());
                parts.extend(stuck(*minutes, *blocking));
            }
            MachineState::Failed {
                component,
                minutes,
                blocking,
            } => {
                parts.push(with(
                    "Deploy failed ({component})",
                    "{component}",
                    component.clone(),
                ));
                parts.extend(stuck(*minutes, *blocking));
            }
            MachineState::Waiting { minutes, blocking } => {
                parts.push(crate::i18n::text(language, "Waiting for a deploy").to_owned());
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

/// What one probe run said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// It printed a commit of the repository.
    Seen(NmkFingerprint),
    /// It failed or timed out: the component is not up (or the machine is unreachable), with
    /// the words for why, e.g. "探测命令失败（exit status: 1）：503".
    Down(String),
    /// It succeeded but printed no commit of the repository: the probe itself is wrong (a
    /// probe succeeds only once it can report the commit), e.g. "探测输出的 410 不是仓库里的提交".
    Malformed(String),
}

/// Run a component's probe in its repository and resolve what it printed to a commit there.
/// Errors are the words for why the machine could not be read.
/// Example: (svc, "cat /opt/svc/REV") printing "9eba316" -> Ok({commit: "9eba316…", dirty:
/// false}); a probe that exits 1 -> Err("探测命令失败（exit status: 1）：…").
pub async fn look(repo: &Path, probe: &str) -> Result<NmkFingerprint, String> {
    match run_probe(repo, probe).await {
        Probe::Seen(print) => Ok(print),
        Probe::Down(error) | Probe::Malformed(error) => Err(error),
    }
}

/// Run a component's probe in its repository and tell what it said (see [`Probe`]).
/// Example: printing "9eba316" -> Seen; exit 1 -> Down; exit 0 printing "410" -> Malformed.
pub async fn run_probe(repo: &Path, probe: &str) -> Probe {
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
        Err(_) => return Probe::Down(format!("探测命令超过 {} 秒没有结束", timeout.as_secs())),
        Ok(Err(error)) => return Probe::Down(format!("探测命令无法启动：{error}")),
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Probe::Down(format!(
            "探测命令失败（{}）：{}",
            output.status,
            stderr.trim().lines().last().unwrap_or_default()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let Some((rev, dirty)) = parse_probe(&stdout) else {
        return Probe::Malformed("探测命令成功了，但没有输出提交号".to_owned());
    };
    let spec = format!("{rev}^{{commit}}");
    let commit =
        match crate::nmk_git::git_exit(repo, &["rev-parse", "--verify", "-q", &spec], &[]).await {
            Ok((true, out, _)) => out.trim().to_owned(),
            _ => return Probe::Malformed(format!("探测输出的 {rev} 不是仓库里的提交")),
        };
    Probe::Seen(NmkFingerprint {
        commit,
        dirty,
        at: crate::file_sink::now_ms(),
    })
}

/// A short commit for messages, e.g. "283ba1b2c3…" -> "283ba1b2".
pub fn short(commit: &str) -> &str {
    &commit[..commit.len().min(8)]
}

/// The refusal of a `--on` case whose machine does not hold the candidate, word for word.
/// Example: ("lab1", "283ba1b2…", false) -> "lab1 上是 283ba1b2，不含你的改动：先 `env use lab1`，
/// 部署好后在上面重新验证，再 result".
pub fn not_contained_text(machine: &str, commit: &str, dirty: bool) -> String {
    let dirty = if dirty { "-dirty" } else { "" };
    format!(
        "{machine} 上是 {}{dirty}，不含你的改动：先 `env use {machine}`，部署好后在上面重新验证，再 result",
        short(commit)
    )
}
