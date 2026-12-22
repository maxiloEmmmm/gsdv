//! Verification v2: a K delivers every case of its step with one way it got its evidence, and
//! gsdv decides only what it can know for sure:
//!
//! - `--cmd "<command>"`: gsdv runs the command in a checkout of the candidate (target branch
//!   plus the branch squashed) and judges by its exit code ([`run`]);
//! - `--on <machine> --evidence <file>`: the K took the evidence on a machine it deployed its
//!   branch to; gsdv keeps the files and M reads them with the diff before it merges;
//! - `--note "<text>"`: nothing to check; M reads the diff before it merges.
//!
//! The only verdict is pass: a case that fails or cannot be verified is not delivered. The
//! ledger keeps the run in flight ([`NmkVerifyRun`]) and the proof of each delivered case
//! ([`NmkVerified`]).
use crate::nmk_spec::Case;
use crate::{nmk_git, nmk_procs, nmk_trunk};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Default time one `--cmd` case may run before it counts as failed, e.g. a full test suite.
const CMD_TIMEOUT: Duration = Duration::from_secs(1800);
/// Lines of a failed command's output quoted to its K; the log keeps all.
const TAIL_LINES: usize = 20;
/// Largest evidence of one `--on` case gsdv keeps.
pub const EVIDENCE_LIMIT: u64 = 50 * 1024 * 1024;

/// Why `--cmd` cases run: a K's delivery, or the accepted change before it lands on a trunk
/// that moved since.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    /// The `--cmd` cases of a K's `result`, on trunk + its branch.
    Gate,
    /// The `--cmd` cases again on the landing candidate.
    Land,
}

impl Purpose {
    /// Journal and digest name, e.g. Gate -> "gate".
    pub fn name(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Land => "land",
        }
    }
}

/// How a K says it verified one case at `result`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkCaseClaim {
    /// gsdv runs this command in the candidate, e.g. "cargo test -p download --test paths".
    Cmd(String),
    /// Evidence taken on a machine, e.g. lab1 with /tmp/k5/fe85.png.
    On {
        /// Machine name, e.g. "lab1".
        machine: String,
        /// Absolute evidence files, e.g. ["/tmp/k5/fe85.png"].
        evidence: Vec<PathBuf>,
    },
    /// Verified by reading, in the K's words, e.g. "读代码确认只删下载产生的文件".
    Note(String),
}

/// What gsdv recorded for one delivered case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkCaseProof {
    /// The command passed on the candidate.
    Cmd(String),
    /// The K's evidence from a machine (older ledgers' `builds` are ignored on load).
    On {
        /// Machine name, e.g. "lab1".
        machine: String,
        /// Evidence files as gsdv keeps them, e.g. ["<store>/evidence/c12/r…/fe85/fe85.png"].
        evidence: Vec<String>,
    },
    /// The K's words; M reads the diff.
    Note(String),
}

impl NmkCaseProof {
    /// Whether `other` delivers the same case the same way (a repeated `result`; fresh copies of
    /// the evidence do not count). Example: Cmd("make t") vs Cmd("make t") -> true; On lab1 vs
    /// On lab2 -> false.
    fn repeats(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Cmd(a), Self::Cmd(b)) | (Self::Note(a), Self::Note(b)) => a == b,
            (Self::On { machine: a, .. }, Self::On { machine: b, .. }) => a == b,
            _ => false,
        }
    }
}

/// The proofs of a delivery, e.g. 55b0 by cmd on tree 4be1, fe85 on lab1.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkVerified {
    /// Tree of the candidate the `--cmd` cases passed on, e.g. "4be1…"; None without any:
    /// a landing then never runs them again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<String>,
    /// Proof of each case by ID, e.g. {"55b0": Cmd(…), "fe85": On{…}}.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cases: BTreeMap<String, NmkCaseProof>,
    /// Why M reads the diff before it merges, e.g. "改动全在测试路径（tests/e2e/a.sh 等）"; None:
    /// gsdv accepts it by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
}

impl NmkVerified {
    /// The `--cmd` cases, e.g. [("55b0", "cargo test")].
    pub fn commands(&self) -> Vec<(String, String)> {
        self.cases
            .iter()
            .filter_map(|(id, proof)| match proof {
                NmkCaseProof::Cmd(command) => Some((id.clone(), command.clone())),
                _ => None,
            })
            .collect()
    }

    /// Whether `cases` deliver the same proofs again, as a repeated `result` does.
    /// Example: {55b0: Cmd("make t")} vs {55b0: Cmd("make t")} -> true.
    pub fn repeats(&self, cases: &BTreeMap<String, NmkCaseProof>) -> bool {
        self.cases.len() == cases.len()
            && self
                .cases
                .iter()
                .all(|(id, proof)| cases.get(id).is_some_and(|other| proof.repeats(other)))
    }
}

/// Where a recorded run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkVerifyState {
    /// Waiting to be started (again), e.g. after a restart.
    Queued,
    /// A background task runs it in this process.
    Running,
}

/// The `--cmd` run of a change in flight, written to the ledger before it starts: of one branch
/// head, e.g. the gate of c84 plan 0 at 9f1e2a.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkVerifyRun {
    /// Gate or Land.
    pub purpose: Purpose,
    /// Plan the delivery answers, e.g. 0.
    pub plan: u64,
    /// Delivered branch head it runs on, squashed onto the trunk, e.g. "9f1e2a".
    pub head: String,
    /// The `result` text, recorded with the delivery once a gate passes.
    pub text: String,
    /// The branch changes nothing against the trunk.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub empty: bool,
    /// The delivery's proofs, the `--cmd` ones still to pass here.
    pub verified: NmkVerified,
    /// Queued or running.
    pub state: NmkVerifyState,
    /// The attempt running it (`LineState::verifies_live` names the same); 0 while queued.
    #[serde(default)]
    pub attempt: u64,
    /// Runs gsdv itself could not carry out so far (checkout, git); the third pauses NMK.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub errors: u32,
}

/// Whether a name is one safe path segment (a change or run ID under `evidence/`).
/// Example: "c12" -> true; "../x" -> false; "" -> false.
pub fn safe_segment(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Serde helper: leave a zero count out. Example: 0 -> true.
fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// Match a K's case names to the step's cases: a name is the case ID, `STEP/ID` or the exact
/// title. Every case needs exactly one claim. Example: cases {55b0, fe85}, claims [55b0 cmd]
/// -> Err("缺 fe85 的验证方式；这个 step 的 case：55b0 …、fe85 …").
pub fn resolve(
    cases: &[Case],
    step: &str,
    claims: Vec<(String, NmkCaseClaim)>,
) -> Result<Vec<(String, NmkCaseClaim)>, String> {
    let listing = || {
        cases
            .iter()
            .map(|case| format!("{} {}", case.id, case.title))
            .collect::<Vec<_>>()
            .join("、")
    };
    let mut resolved: Vec<(String, NmkCaseClaim)> = Vec::new();
    for (name, claim) in claims {
        let id = name
            .strip_prefix(&format!("{step}/"))
            .unwrap_or(&name)
            .to_owned();
        let case = cases
            .iter()
            .find(|case| case.id == id || case.title == name.trim())
            .ok_or_else(|| {
                format!(
                    "这个 step 没有 case「{name}」；--case 写 case ID：{}",
                    listing()
                )
            })?;
        if resolved.iter().any(|(seen, _)| *seen == case.id) {
            return Err(format!(
                "case {} 写了两次；每条 case 只写一种验证方式",
                case.id
            ));
        }
        resolved.push((case.id.clone(), claim));
    }
    let missing: Vec<&str> = cases
        .iter()
        .filter(|case| !resolved.iter().any(|(id, _)| *id == case.id))
        .map(|case| case.id.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "缺 {} 的验证方式：一条 result 交齐全部 case，每条 case 用 --case ID 加 --cmd \"命令\"、--on 机器 --evidence 文件 或 --note \"说明\" 之一交付。这个 step 的 case：{}。没过或没法验的不要交付：没做到就接着做，机器上不是你的构建就自己部署，卡在别人那里用 `depend` 或 `ask`",
            missing.join("、"),
            listing()
        ));
    }
    Ok(resolved)
}

/// Copy one case's evidence into gsdv's store (the K's `$TMPDIR` goes with its worktree):
/// `<dir>/<file name>`, at most [`EVIDENCE_LIMIT`] in all. Returns the stored paths.
/// Example: ("/s/evidence/c12/r1/fe85", ["/tmp/k5/fe85.png"]) -> ["/s/evidence/c12/r1/fe85/fe85.png"].
pub async fn keep_evidence(dir: &Path, files: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut total = 0;
    for file in files {
        let meta = tokio::fs::metadata(file)
            .await
            .map_err(|error| format!("证据文件 {} 读不到：{error}", file.display()))?;
        if !meta.is_file() {
            return Err(format!("证据 {} 不是文件", file.display()));
        }
        total += meta.len();
    }
    if total > EVIDENCE_LIMIT {
        return Err(format!(
            "一条 case 的证据超过 {} MB",
            EVIDENCE_LIMIT / 1024 / 1024
        ));
    }
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let mut kept = Vec::new();
    let mut names = BTreeSet::new();
    for file in files {
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "evidence".into());
        // Two files of the same name keep both.
        let name = if names.insert(name.clone()) {
            name
        } else {
            format!("{}-{name}", names.len())
        };
        let target = dir.join(&name);
        tokio::fs::copy(file, &target)
            .await
            .map_err(|error| format!("证据文件 {} 复制失败：{error}", file.display()))?;
        kept.push(target.to_string_lossy().into_owned());
    }
    Ok(kept)
}

/// Immutable inputs of one `--cmd` run, e.g. the gate of c84 on main + nmk/c84.
#[derive(Debug, Clone)]
pub struct CmdJob {
    /// Workspace using its own store.
    pub workspace: PathBuf,
    /// Repository of the change, e.g. /w/svc.
    pub repo: PathBuf,
    /// Directory name of the repository under `runs/`, e.g. "svc-1f2e3d4c".
    pub repo_key: String,
    /// Target branch the candidate is cut from, e.g. "main".
    pub trunk: String,
    /// Delivered head squashed onto it, e.g. "9f1e2a".
    pub head: String,
    /// Change, for the evidence directory, e.g. "c84".
    pub change: String,
    /// Cases to run in order, e.g. [("55b0", "cargo test -p download")].
    pub cases: Vec<(String, String)>,
}

/// What a `--cmd` run came to.
#[derive(Debug)]
pub enum CmdOutcome {
    /// Every command exited 0 on the candidate with this tree, e.g. "4be1…".
    Passed(String),
    /// A command failed: its case and what it printed last, with the log path.
    Failed {
        /// Case ID, e.g. "55b0".
        case: String,
        /// Exit status, output tail and log path.
        detail: String,
    },
    /// The delivery no longer merges into the current trunk: conflicting paths.
    Conflict(Vec<String>),
    /// gsdv could not run it, e.g. "target branch main is gone".
    Error(String),
}

/// Keeps a run going while it lives, e.g. one per running change in `LineState`; dropping it
/// (the change was cancelled, amended or delivered again, its workspace closed) ends the run.
pub type Keep = tokio::sync::watch::Sender<()>;
/// The run's side of a [`Keep`]: `changed()` returns once that was dropped.
pub type Kept = tokio::sync::watch::Receiver<()>;

/// Process marker name of every `--cmd` run, as an agent's ID is of its processes.
pub const VERIFY_MARKER: &str = "verify";

/// The candidate checked out in a detached worktree of its own, removed after the run. No pool
/// and no cap: every run starts at once (the disk guard pauses NMK if space runs out).
struct Checkout {
    /// Repository the worktree belongs to, e.g. `/w/svc`.
    repo: PathBuf,
    /// Root of the detached worktree, e.g. `<store>/runs/svc-1f2e3d4c/r9c1f…`.
    tree: PathBuf,
}

impl Checkout {
    /// Check the candidate out in a new directory of the repository's runs; its ignored files
    /// are the shared checkout's build state, cloned copy-on-write ([`crate::nmk_seed`]).
    /// Example: three parallel runs of svc use three runs/svc-…/r<random> directories.
    async fn take(repo: &Path, repo_key: &str, candidate: &str, base: &Path) -> Result<Self> {
        let runs = base.join("runs").join(repo_key);
        let tree = runs.join(format!("r{:016x}", rand::random::<u64>()));
        let tree_path = tree.to_str().context("checkout path is not UTF-8")?;
        tokio::fs::create_dir_all(&runs).await?;
        nmk_git::git(
            repo,
            &["worktree", "add", "--detach", tree_path, candidate],
            &[],
        )
        .await?;
        crate::nmk_seed::seed(repo, &tree).await;
        Ok(Self {
            repo: repo.to_owned(),
            tree,
        })
    }

    /// Remove the worktree and its git record, whatever the run's outcome; a failure leaves a
    /// directory `git worktree prune` and the next removal clean up. Example: after the last
    /// case -> runs/svc-…/r9c1f… is gone.
    async fn remove(self) {
        let path = self.tree.to_string_lossy().into_owned();
        let removed =
            nmk_git::git(&self.repo, &["worktree", "remove", "--force", &path], &[]).await;
        if removed.is_err() {
            let _ = tokio::fs::remove_dir_all(&self.tree).await;
            let _ = nmk_git::git(&self.repo, &["worktree", "prune"], &[]).await;
        }
    }
}

/// The last `lines` lines of `text`, e.g. ("a\nb\nc", 2) -> "b\nc".
fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// Run one command in `tree`: `sh -c`, gsdv's own environment without identity (`GSDV_*`,
/// `NMK_*`, `CODEX_*`), its own `$TMPDIR`; output to `log`. Ok(None) on exit 0,
/// Ok(Some(detail)) on a failure or the timeout; Err when `kept` ended, the command stopped.
/// `timeout_env` names the variable overriding the default `timeout` in seconds.
/// Example: ("exit 3") -> Some("exit status: 3：…最后 20 行…\n日志：<log>").
async fn run_shell(
    tree: &Path,
    command: &str,
    marker: &str,
    log: &Path,
    kept: &mut Kept,
    (timeout_env, timeout): (&str, Duration),
) -> Result<Option<String>> {
    anyhow::ensure!(kept.has_changed().is_ok(), "the run was stopped");
    let timeout = std::env::var(timeout_env)
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|secs| *secs > 0)
        .map_or(timeout, Duration::from_secs);
    let tmp = tree.with_extension("tmp");
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    tokio::fs::create_dir_all(&tmp).await?;
    let mut child = tokio::process::Command::new("sh");
    child
        .args(["-c", command])
        .current_dir(tree)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        if key.to_str().is_some_and(|key| {
            key.starts_with("GSDV_") || key.starts_with("NMK_") || key.starts_with("CODEX_")
        }) {
            child.env_remove(key);
        }
    }
    child.env("TMPDIR", &tmp).env(nmk_procs::MARKER_ENV, marker);
    // Dropping the losing branch kills `sh`; what it started is ended by its marker.
    let output = tokio::select! {
        output = tokio::time::timeout(timeout, child.output()) => Some(output),
        _ = kept.changed() => None,
    };
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    let (status, text) = match output {
        None => {
            nmk_procs::stop_marked(vec![marker.to_owned()], Vec::new()).await;
            anyhow::bail!("the run was stopped");
        }
        Some(Err(_)) => {
            nmk_procs::stop_marked(vec![marker.to_owned()], Vec::new()).await;
            let note = format!("超过 {} 秒没有结束", timeout.as_secs());
            tokio::fs::write(log, &note).await?;
            return Ok(Some(format!("{note}\n日志：{}", log.display())));
        }
        Some(Ok(output)) => {
            let output = output.context("start the command")?;
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            (output.status, text)
        }
    };
    tokio::fs::write(log, &text).await?;
    if status.success() {
        return Ok(None);
    }
    Ok(Some(format!(
        "{status}：\n{}\n日志：{}",
        tail(&text, TAIL_LINES),
        log.display()
    )))
}

/// Squash the delivered head onto the head of the target branch and run every case's command in a
/// checkout of it, in order, stopping at the first failure. Evidence (one log per case) goes to
/// `<store>/evidence/<change>/<run>/`. Ends early
/// once `kept` does. Background only.
/// Example: (main, 9f1e2a, [("55b0", "cargo test")]) -> Passed(tree of the candidate).
pub async fn run(job: &CmdJob, mut kept: Kept) -> CmdOutcome {
    let outcome = async {
        let base = crate::nmk_worktree::workspace_dir(&job.workspace)
            .context("NMK store directory is unavailable")?;
        let old = nmk_trunk::branch_head(&job.repo, &job.trunk)
            .await?
            .ok_or_else(|| anyhow::anyhow!("target branch {} is gone", job.trunk))?;
        let candidate =
            match nmk_trunk::squash_commit(&job.repo, &old, &job.head, "NMK candidate").await? {
                nmk_trunk::Squashed::Commit(commit, _) => commit,
                nmk_trunk::Squashed::Conflict(files) => return Ok(CmdOutcome::Conflict(files)),
            };
        let tree = nmk_git::git(
            &job.repo,
            &["rev-parse", &format!("{candidate}^{{tree}}")],
            &[],
        )
        .await?;
        let checkout = Checkout::take(&job.repo, &job.repo_key, &candidate, &base).await?;
        let ran = run_cases(job, &checkout.tree, &base, tree, &mut kept).await;
        checkout.remove().await;
        ran
    }
    .await;
    outcome.unwrap_or_else(|error| CmdOutcome::Error(format!("{error:#}")))
}

/// Run every case's command in `checkout`, in order, stopping at the first failure; one log per
/// case under `<base>/evidence/<change>/<run>/`. `tree` is the candidate's tree object.
/// Example: [("55b0", "true")] -> Passed(tree).
async fn run_cases(
    job: &CmdJob,
    checkout: &Path,
    base: &Path,
    tree: String,
    kept: &mut Kept,
) -> Result<CmdOutcome> {
    let evidence = base
        .join("evidence")
        .join(&job.change)
        .join(format!("r{:016x}", rand::random::<u64>()));
    tokio::fs::create_dir_all(&evidence).await?;
    let marker = nmk_procs::marker(&job.workspace, VERIFY_MARKER, rand::random());
    for (case, command) in &job.cases {
        let log = evidence.join(format!("{case}.log"));
        let limit = ("GSDV_NMK_CMD_TIMEOUT_SECS", CMD_TIMEOUT);
        if let Some(detail) = run_shell(checkout, command, &marker, &log, kept, limit).await? {
            return Ok(CmdOutcome::Failed {
                case: case.clone(),
                detail: format!("`{command}` {detail}"),
            });
        }
    }
    Ok(CmdOutcome::Passed(tree))
}
