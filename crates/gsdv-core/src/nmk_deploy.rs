//! One deploy gsdv runs on a test machine (background only): merge the target branch with the
//! branch of every K using or waiting for the machine (the asking K's alone when that does not
//! merge), check that build out in a gsdv-owned directory, run each component's registered deploy
//! command there, wait until its probe reports the build (deployed is not ready: the probe is the
//! readiness check) and tell which uses the deployed build now holds.
//! The runtime decides who goes in and applies the outcome ([`crate::nmk_env`]).
use crate::nmk_env::{NmkFingerprint, Probe};
use crate::nmk_patch::{Containment, Need};
use crate::{nmk_git, nmk_procs, nmk_trunk};
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Default time one deploy command may run, e.g. an upload and a slow first start.
const DEPLOY_TIMEOUT: Duration = Duration::from_secs(1800);
/// Default time a deployed component has to come up (its probe reports the build): a first
/// start that rebuilds data takes minutes (5-7 on a machine's first install in the replays),
/// and a service still down after 10 is broken, which its registrant should hear while the
/// waiting Ks' work is fresh. `GSDV_NMK_READY_TIMEOUT_SECS` overrides it.
const READY_TIMEOUT: Duration = Duration::from_secs(600);
/// First pause between two readiness probes; it doubles up to [`READY_PAUSE_MAX`].
const READY_PAUSE: Duration = Duration::from_secs(1);
/// Longest pause between two readiness probes (a probe is a cheap read).
const READY_PAUSE_MAX: Duration = Duration::from_secs(15);

/// Immutable inputs of one deploy, e.g. lab1 svc for c12 (asked) and c14.
#[derive(Debug, Clone)]
pub struct DeployJob {
    /// Workspace using its own store.
    pub workspace: PathBuf,
    /// Repository of the components (absolute), e.g. /w/svc.
    pub repo: PathBuf,
    /// Directory name of the repository under the store, e.g. "svc-1f2e3d4c".
    pub repo_key: String,
    /// Machine, e.g. "lab1".
    pub machine: String,
    /// Target branch the build starts from, e.g. "main".
    pub trunk: String,
    /// (change, branch ref) of every K in the build, the asking one first, e.g.
    /// [("c12", "refs/heads/nmk/c12"), ("c14", "refs/heads/nmk/c14")].
    pub branches: Vec<(String, String)>,
    /// (component, deploy command, probe) of the repository's components on the machine.
    pub components: Vec<(String, String, String)>,
    /// The environment object's variables.
    pub vars: BTreeMap<String, String>,
    /// (agent, what its candidate needs) of every use of the machine on this repository.
    pub checks: Vec<(String, Need)>,
    /// Set when the components' commands were registered again: the deploy stops at its next
    /// step (before a deploy command, between readiness probes) so the new commands run.
    pub superseded: Arc<AtomicBool>,
}

/// What a deploy came to.
#[derive(Debug)]
pub enum DeployOutcome {
    /// The build runs on the machine.
    Deployed {
        /// Its commit, e.g. "9eba316…".
        rev: String,
        /// Changes it merges, e.g. ["c12", "c14"].
        included: Vec<String>,
        /// What each component's probe saw after it.
        seen: Vec<(String, NmkFingerprint)>,
        /// (agent, its candidate is held) for every checked use.
        holds: Vec<(String, bool)>,
    },
    /// The asking K's branch does not merge into the target branch by itself.
    Conflict(Vec<String>),
    /// The components' commands were registered again while it ran: deploy with the new ones.
    Superseded,
    /// A deploy command or probe failed (or gsdv could not prepare the build): which component
    /// (None for the build itself) and what it said.
    Failed {
        /// The component, e.g. Some("svc").
        component: Option<String>,
        /// What failed, e.g. "exit status: 2：…".
        error: String,
        /// The deploy command succeeded but the probe never reported the build in time.
        unready: bool,
    },
}

/// A machine name as one path segment, e.g. ".69" -> "_69"; "lab1" -> "lab1".
fn segment(machine: &str) -> String {
    machine
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The merged build: the target branch head with every branch squashed in; the asking branch
/// alone when they do not merge together. Example: main + nmk/c12 + nmk/c14 -> ("7c0d…",
/// ["c12", "c14"]); conflicting -> ("4be1…", ["c12"]).
async fn build(job: &DeployJob) -> Result<Result<(String, Vec<String>), Vec<String>>> {
    let trunk = nmk_trunk::branch_head(&job.repo, &job.trunk)
        .await?
        .with_context(|| format!("target branch {} is gone", job.trunk))?;
    let message = format!("NMK deploy {}", job.machine);
    let mut tries = vec![job.branches.clone()];
    if job.branches.len() > 1 {
        tries.push(job.branches[..1].to_vec());
    }
    let mut last = Vec::new();
    for branches in tries {
        let mut heads = Vec::new();
        for (_, branch) in &branches {
            heads.push(nmk_git::git(&job.repo, &["rev-parse", branch], &[]).await?);
        }
        match nmk_trunk::squash_commit(&job.repo, &trunk, &heads, &message).await? {
            nmk_trunk::Squashed::Commit(commit, _) => {
                let included = branches.into_iter().map(|(change, _)| change).collect();
                return Ok(Ok((commit, included)));
            }
            nmk_trunk::Squashed::Conflict(files) => last = files,
        }
    }
    Ok(Err(last))
}

/// Check `rev` out in the gsdv-owned directory of this repository and machine, named like the
/// repository, e.g. `<store>/deploys/svc-1f2e/lab1/svc`, keeping the reference
/// `refs/nmk/deploy/lab1` on it; its ignored files are the shared checkout's build state,
/// cloned copy-on-write ([`crate::nmk_seed`]).
async fn checkout(job: &DeployJob, base: &Path, rev: &str) -> Result<PathBuf> {
    let name = segment(&job.machine);
    nmk_git::git(
        &job.repo,
        &["update-ref", &format!("refs/nmk/deploy/{name}"), rev],
        &[],
    )
    .await?;
    // The checkout keeps the repository's own directory name: deploy tooling often derives the
    // application from it (e.g. `basename "$PWD"`).
    let repo_name = job
        .repo
        .file_name()
        .context("repository has no directory name")?;
    let dir = base
        .join("deploys")
        .join(&job.repo_key)
        .join(&name)
        .join(repo_name);
    if tokio::fs::try_exists(dir.join(".git")).await? {
        nmk_git::git(&dir, &["switch", "--detach", "--force", rev], &[]).await?;
        nmk_git::git(&dir, &["clean", "-ffdx"], &[]).await?;
    } else {
        tokio::fs::create_dir_all(dir.parent().context("deploy directory")?).await?;
        let path = dir.to_str().context("deploy path is not UTF-8")?;
        nmk_git::git(&job.repo, &["worktree", "add", "--detach", path, rev], &[]).await?;
    }
    // Cleaned or new: either way it starts from the shared checkout's build state.
    crate::nmk_seed::seed(&job.repo, &dir).await;
    Ok(dir)
}

/// Probe a just-deployed component until it reports the build `rev` (clean), with a doubling
/// pause, for at most [`READY_TIMEOUT`]; the error names the bound and the last thing the probe
/// said; Ok(None) once `superseded` is set. A probe that succeeds without printing a commit is
/// wrong, not waiting for a service: that fails at once. Example: a service answering 503 for 90 s, then
/// printing rev -> Ok(Some) after ~90 s; still 503 after 10 min -> Err("部署命令成功了，但 600
/// 秒内探测没有报出 9eba316c：探测命令失败（…）：503").
async fn ready(
    repo: &Path,
    probe: &str,
    rev: &str,
    superseded: &AtomicBool,
) -> Result<Option<NmkFingerprint>, String> {
    let bound = std::env::var("GSDV_NMK_READY_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|secs| *secs > 0)
        .map_or(READY_TIMEOUT, Duration::from_secs);
    let deadline = tokio::time::Instant::now() + bound;
    let mut pause = READY_PAUSE;
    loop {
        if superseded.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let last = match crate::nmk_env::run_probe(repo, probe).await {
            Probe::Seen(print) if print.commit == rev && !print.dirty => return Ok(Some(print)),
            Probe::Seen(print) => format!(
                "探测看到的是 {}{}",
                crate::nmk_env::short(&print.commit),
                if print.dirty { "-dirty" } else { "" }
            ),
            Probe::Down(error) => error,
            Probe::Malformed(error) => {
                return Err(format!(
                    "{error}：探测命令要在服务就绪时打印它运行的提交（没就绪就失败退出），不能打印别的"
                ));
            }
        };
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Err(format!(
                "部署命令成功了，但 {} 秒内探测没有报出 {}（服务没有就绪）：{last}",
                bound.as_secs(),
                crate::nmk_env::short(rev)
            ));
        }
        // Never sleep past the bound: the last probe runs at the deadline.
        tokio::time::sleep(pause.min(deadline - now)).await;
        pause = (pause * 2).min(READY_PAUSE_MAX);
    }
}

/// Run one deploy (see the module doc). Example: lab1 svc for [c12, c14] whose deploy command
/// succeeds and whose probe prints the build once the service is up -> Deployed {rev, [c12,
/// c14], …, [(k5, true), (k7, true)]}.
pub async fn run(job: &DeployJob) -> DeployOutcome {
    let failed = |component: Option<&str>, error: String| DeployOutcome::Failed {
        component: component.map(str::to_owned),
        error,
        unready: false,
    };
    let base = match crate::nmk_worktree::workspace_dir(&job.workspace) {
        Some(base) => base,
        None => return failed(None, "NMK store directory is unavailable".into()),
    };
    let (rev, included) = match build(job).await {
        Ok(Ok(built)) => built,
        Ok(Err(files)) => return DeployOutcome::Conflict(files),
        Err(error) => return failed(None, format!("{error:#}")),
    };
    let dir = match checkout(job, &base, &rev).await {
        Ok(dir) => dir,
        Err(error) => return failed(None, format!("{error:#}")),
    };
    let marker = nmk_procs::marker(&job.workspace, "deploy", rand::random());
    let mut seen = Vec::new();
    for (component, deploy, probe) in &job.components {
        if job.superseded.load(Ordering::Relaxed) {
            return DeployOutcome::Superseded;
        }
        let command = deploy.replace("{rev}", &rev);
        let log = base
            .join("deploys")
            .join(format!("{}-{component}.log", segment(&job.machine)));
        match crate::nmk_verify::run_shell(
            &dir,
            &command,
            &job.vars,
            &marker,
            &log,
            ("GSDV_NMK_DEPLOY_TIMEOUT_SECS", DEPLOY_TIMEOUT),
        )
        .await
        {
            Ok(None) => {}
            Ok(Some(detail)) => return failed(Some(component), format!("`{command}` {detail}")),
            Err(error) => return failed(Some(component), format!("{error:#}")),
        }
        match ready(&job.repo, probe, &rev, &job.superseded).await {
            Ok(Some(print)) => seen.push((component.clone(), print)),
            Ok(None) => return DeployOutcome::Superseded,
            Err(error) => {
                return DeployOutcome::Failed {
                    component: Some(component.clone()),
                    error,
                    unready: true,
                };
            }
        }
    }
    let mut holds = Vec::new();
    for (agent, need) in &job.checks {
        let held = matches!(
            crate::nmk_patch::holds(&job.repo, &rev, need).await,
            Ok(Containment::Contained)
        );
        holds.push((agent.clone(), held));
    }
    DeployOutcome::Deployed {
        rev,
        included,
        seen,
        holds,
    }
}
