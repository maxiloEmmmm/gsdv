//! Run the project Makefile’s Suite targets from a committed candidate.

use super::{nmk_git, nmk_procs, nmk_qa, nmk_run_slots, nmk_spec};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;
use tokio::process::{Child, Command};

/// Immutable inputs for one suite run, e.g. gate c84 on its squash candidate.
#[derive(Debug, Clone)]
pub(crate) struct Job {
    /// Workspace using its own store and local QA history.
    pub workspace: PathBuf,
    /// Document path relative to the workspace.
    pub document: PathBuf,
    /// Stable leaf step ID.
    pub step: String,
    /// Change ID for evidence grouping.
    pub change: String,
    /// Run purpose for the evidence manifest.
    pub purpose: &'static str,
}

/// The report and its evidence location.
#[derive(Debug)]
pub(crate) struct Finished {
    /// Status and per-case assessment.
    pub report: nmk_qa::Report,
    /// Evidence directory containing the published archives.
    pub evidence: PathBuf,
}

impl Finished {
    /// Summarize observed failures and evidence, e.g. `Failed: marjie/k3f9 […]; evidence …`.
    pub(crate) fn summary(&self) -> String {
        let details = self
            .report
            .cases
            .iter()
            .map(|(name, case)| {
                if case.detail.is_empty() {
                    format!("{name}: {:?}", case.verdict)
                } else {
                    format!("{name}: {:?} ({})", case.verdict, case.detail)
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            "{:?}: {}{}{}\nEvidence: {}",
            self.report.verdict,
            self.report.detail,
            if self.report.detail.is_empty() || details.is_empty() {
                ""
            } else {
                "; "
            },
            details,
            self.evidence.display(),
        )
    }
}

/// Run the same committed candidate again once when the initial evidence is invalid.
pub(crate) async fn execute(repo: &Path, candidate: &str, job: &Job) -> Finished {
    let slot = nmk_run_slots::take().await;
    let mut result = attempt(repo, candidate, job, slot.number).await;
    if result.report.verdict == nmk_qa::Verdict::Invalid {
        result = attempt(repo, candidate, job, slot.number).await;
    }
    result
}

/// Allocate one evidence directory, prepare the checkout and preserve a report even on error.
async fn attempt(repo: &Path, candidate: &str, job: &Job, slot: usize) -> Finished {
    let run_id = format!("r{:032x}", rand::random::<u128>());
    let base = super::nmk_worktree::workspace_dir(&job.workspace);
    let evidence = base
        .as_ref()
        .map(|dir| dir.join("evidence").join(&job.change).join(&run_id))
        .unwrap_or_default();
    let outcome = async {
        let base = base.context("NMK store directory is unavailable")?;
        let result = run_candidate(repo, candidate, job, &run_id, &base, &evidence, slot).await;
        result
    }
    .await;
    let report = match outcome {
        Ok(report) => report,
        Err(error) => nmk_qa::Report {
            verdict: nmk_qa::Verdict::Invalid,
            cases: BTreeMap::new(),
            detail: format!("{error:#}"),
        },
    };
    if !evidence.as_os_str().is_empty() {
        let metadata = json!({
            "run_id": run_id, "purpose": job.purpose, "candidate": candidate,
            "change": job.change, "step": job.step, "assessment": report,
        });
        if let Err(error) = tokio::fs::write(evidence.join("meta.json"), metadata.to_string()).await
        {
            log::warn!("cannot record NMK suite evidence: {error}");
        }
    }
    Finished { report, evidence }
}

/// Run catalog and suites in a reusable detached checkout reserved to this run.
async fn run_candidate(
    repo: &Path,
    candidate: &str,
    job: &Job,
    run_id: &str,
    base: &Path,
    evidence: &Path,
    slot: usize,
) -> Result<nmk_qa::Report> {
    let relative = job.workspace.strip_prefix(repo)?;
    let runs = base.join("runs");
    let tree = runs.join(format!("r{slot}"));
    let tree_path = tree.to_str().context("QA checkout path is not UTF-8")?;
    let cache = runs.join(format!("target-r{slot}"));
    tokio::fs::create_dir_all(evidence).await?;
    tokio::fs::create_dir_all(&runs).await?;
    if tokio::fs::try_exists(tree.join(".git")).await? {
        nmk_git::git(&tree, &["switch", "--detach", "--force", candidate], &[]).await?;
        nmk_git::git(&tree, &["clean", "-ffdx"], &[]).await?;
    } else {
        nmk_git::git(
            repo,
            &["worktree", "add", "--detach", tree_path, candidate],
            &[],
        )
        .await?;
        let _ = super::nmk_worktree::seed_build(&[job.workspace.join("target")], &cache).await;
    }
    let cwd = tree.join(relative);
    let marker = nmk_procs::marker(&job.workspace, "suite", rand::random());
    run_make(&cwd, job, run_id, base, evidence, &marker, &cache).await
}

/// Execute the project contract from the checked out source and evaluate the required cases.
async fn run_make(
    cwd: &Path,
    job: &Job,
    run_id: &str,
    base: &Path,
    evidence: &Path,
    marker: &str,
    target: &Path,
) -> Result<nmk_qa::Report> {
    let document = tokio::fs::read_to_string(cwd.join(&job.document)).await?;
    let cases = nmk_spec::cases(&document, &job.step)?;
    let catalog = make(cwd, "qa-catalog", evidence, marker, &[]).await?;
    tokio::fs::write(evidence.join("catalog.json"), &catalog.stdout).await?;
    tokio::fs::write(evidence.join("catalog.stderr.log"), &catalog.stderr).await?;
    if !catalog.status.success() {
        bail!(
            "qa-catalog failed: {}",
            String::from_utf8_lossy(&catalog.stderr).trim()
        );
    }
    let parsed: nmk_qa::Catalog = nmk_qa::decode(&catalog.stdout, "catalog")?;
    let suites = parsed.select(&job.step)?;
    let tree = nmk_git::git(cwd, &["rev-parse", "HEAD^{tree}"], &[]).await?;
    cache_catalog(base, &tree, &catalog.stdout).await?;
    if parsed.campaign_prepare {
        let prepared = make(
            cwd,
            "qa-prepare",
            evidence,
            marker,
            &[("QA_CAMPAIGN_ID", run_id)],
        )
        .await?;
        if !prepared.status.success() {
            bail!(
                "qa-prepare failed: {}",
                String::from_utf8_lossy(&prepared.stderr).trim()
            );
        }
    }
    let history = base.join("qa-history");
    let bundle = evidence.join("bundle");
    let history_value = history.to_str().context("invalid QA history path")?;
    let target_value = target.to_str().context("invalid Cargo target path")?;
    let bundle_value = bundle.to_str().context("invalid QA bundle path")?;
    let mut results = Vec::new();
    for suite in suites {
        let _claims = nmk_run_slots::claims(suite).await;
        let mut leases = Vec::new();
        let suite_id = format!("{run_id}-{}", suite.name);
        let build_error = evidence.join(format!("{}.build-error", suite.name));
        let build_error_value = build_error.to_str().context("invalid build error path")?;
        let run = async {
            let resources: BTreeSet<_> = suite
                .resource_claims
                .iter()
                .filter(|claim| claim.mode == "exclusive")
                .map(|claim| claim.resource.as_str())
                .collect();
            for resource in resources {
                acquire(cwd, evidence, marker, resource, &mut leases).await?;
            }
            let mut env = vec![
                ("QA_RUN_ID", suite_id.as_str()),
                ("QA_SUITE", suite.name.as_str()),
                ("QA_SUITE_MODE", suite.mode.as_str()),
                ("QA_RUNTIME_PROFILE", suite.runtime_profile.as_str()),
                ("QA_HISTORY_DIR", history_value),
                ("BUILD_ERROR_FILE", build_error_value),
                ("CARGO_TARGET_DIR", target_value),
            ];
            if tokio::fs::try_exists(&bundle).await? {
                env.push(("QA_BUNDLE_DIR", bundle_value));
            }
            if let [lease] = leases.as_slice() {
                env.push(("LEASE", lease.id.as_str()));
            }
            let output = make(cwd, "qa-run", evidence, marker, &env).await?;
            tokio::fs::write(
                evidence.join(format!("{}.stdout.log", suite.name)),
                &output.stdout,
            )
            .await?;
            tokio::fs::write(
                evidence.join(format!("{}.stderr.log", suite.name)),
                &output.stderr,
            )
            .await?;
            if output.status.code().is_none() || tokio::fs::try_exists(&build_error).await? {
                bail!(
                    "qa-run {} did not complete: {}",
                    suite.name,
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            let archive = evidence.join("archive").join(&suite.name).join(&suite_id);
            for required in ["manifest.json", "report.json"] {
                let _: serde_json::Value =
                    nmk_qa::decode(&tokio::fs::read(archive.join(required)).await?, required)?;
            }
            let report: nmk_qa::RunResult = nmk_qa::decode(
                &tokio::fs::read(archive.join("result.json")).await?,
                "result",
            )?;
            report.validate(suite, &suite_id)?;
            // GNU make reports any recipe error with status 2. A valid failed
            // archive distinguishes the runner's result from a broken recipe.
            if !output.status.success() && report.status == "passed" {
                bail!("qa-run {} failed after reporting success", suite.name);
            }
            Ok::<_, anyhow::Error>(report)
        }
        .await;
        let release = release(cwd, evidence, marker, leases).await;
        let report = run?;
        release?;
        results.push((suite, report));
    }
    let report = nmk_qa::judge(&cases, &results)?;
    if job.purpose != "probe" && report.verdict == nmk_qa::Verdict::Passed {
        for (suite, run) in &results {
            let archive = evidence.join("archive").join(&suite.name).join(&run.run_id);
            let destination = history.join(&suite.name).join(&run.run_id);
            publish_history(&archive, &destination).await?;
        }
    }
    Ok(report)
}

/// Resolve the Catalog for a precise source tree, e.g. a candidate that later became trunk.
pub(crate) async fn cached_catalog(base: &Path, tree: &str) -> Option<nmk_qa::Catalog> {
    let bytes = tokio::fs::read(base.join("catalog").join(format!("{tree}.json")))
        .await
        .ok()?;
    nmk_qa::decode(&bytes, "cached catalog").ok()
}

/// Save a Catalog parsed from that exact candidate without exposing a partial file.
async fn cache_catalog(base: &Path, tree: &str, bytes: &[u8]) -> Result<()> {
    let dir = base.join("catalog");
    tokio::fs::create_dir_all(&dir).await?;
    let temporary = dir.join(format!(".catalog-{:032x}", rand::random::<u128>()));
    tokio::fs::write(&temporary, bytes).await?;
    let destination = dir.join(format!("{tree}.json"));
    if let Err(error) = tokio::fs::rename(&temporary, destination).await {
        let _ = tokio::fs::remove_file(&temporary).await;
        return Err(error.into());
    }
    Ok(())
}

/// Publish an Archive to the local history without exposing an incomplete copy.
async fn publish_history(archive: &Path, destination: &Path) -> Result<()> {
    let parent = destination
        .parent()
        .context("QA history has no parent directory")?;
    tokio::fs::create_dir_all(parent).await?;
    let temporary = parent.join(format!(".nmk-copy-{:032x}", rand::random::<u128>()));
    let output = Command::new("cp")
        .arg("-R")
        .arg(archive)
        .arg(&temporary)
        .output()
        .await?;
    if !output.status.success() {
        let _ = tokio::fs::remove_dir_all(&temporary).await;
        bail!(
            "publish QA history: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    if let Err(error) = tokio::fs::rename(&temporary, destination).await {
        let _ = tokio::fs::remove_dir_all(&temporary).await;
        return Err(error.into());
    }
    Ok(())
}

/// Execute a Make target within its limit, stopping its descendants before a retry.
async fn make(
    cwd: &Path,
    target: &str,
    evidence: &Path,
    marker: &str,
    env: &[(&str, &str)],
) -> Result<Output> {
    let configured = std::env::var("GSDV_NMK_RUN_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(600);
    // Disjoint markers keep a timed-out recipe from killing the Suite's lease heartbeat.
    let invocation = format!("{marker}/{:032x}", rand::random::<u128>());
    let mut command = make_command(cwd, target, evidence, &invocation, env);
    let mut output = Box::pin(command.output());
    match tokio::time::timeout(Duration::from_secs(configured), &mut output).await {
        Ok(result) => result.with_context(|| format!("start {target}")),
        Err(_) => {
            nmk_procs::stop_marked(vec![invocation], Vec::new()).await;
            drop(output);
            bail!("{target} timed out");
        }
    }
}

/// Build a clean local invocation, e.g. inherited QA_ENDPOINT is cleared.
fn make_command(
    cwd: &Path,
    target: &str,
    evidence: &Path,
    marker: &str,
    env: &[(&str, &str)],
) -> Command {
    let mut command = Command::new("make");
    command
        .args(["-s", "--no-print-directory", target])
        .current_dir(cwd)
        .env(nmk_procs::MARKER_ENV, marker)
        .kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        if key.to_str().is_some_and(|key| key.starts_with("QA_")) {
            command.env_remove(key);
        }
    }
    command
        .env_remove("NOWAIT")
        .env_remove("MAKEFLAGS")
        .env_remove("MFLAGS");
    command
        .env("QA_PROFILE", "0")
        .env("QA_OUTPUT_DIR", evidence)
        .envs(env.iter().copied());
    command
}

/// Project lease and its heartbeating process.
struct Lease {
    /// Resource selector, e.g. desktop.
    resource: String,
    /// Project-issued lease ID.
    id: String,
    /// The Makefile's lease-hold process.
    hold: Option<Child>,
}

/// Acquire one named resource and register it for release even if the heartbeat cannot start.
async fn acquire(
    cwd: &Path,
    evidence: &Path,
    marker: &str,
    resource: &str,
    leases: &mut Vec<Lease>,
) -> Result<()> {
    let output = make(
        cwd,
        "lease-acquire",
        evidence,
        marker,
        &[("KIND", resource)],
    )
    .await?;
    if !output.status.success() {
        bail!(
            "lease-acquire {resource} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let reply: serde_json::Value = nmk_qa::decode(&output.stdout, "lease-acquire")?;
    let id = reply
        .get("lease_id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| nmk_qa::safe_segment(id))
        .context("lease-acquire returned no valid lease ID")?
        .to_owned();
    leases.push(Lease {
        resource: resource.to_owned(),
        id,
        hold: None,
    });
    let lease = leases.last_mut().expect("just acquired");
    let owner = std::process::id().to_string();
    lease.hold = Some(
        make_command(
            cwd,
            "lease-hold",
            evidence,
            marker,
            &[("KIND", resource), ("LEASE", &lease.id), ("OWNER", &owner)],
        )
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?,
    );
    Ok(())
}

/// Stop every heartbeat and release slots in reverse order, even if one release fails.
async fn release(cwd: &Path, evidence: &Path, marker: &str, leases: Vec<Lease>) -> Result<()> {
    let mut result = Ok(());
    for mut lease in leases.into_iter().rev() {
        if let Some(mut hold) = lease.hold.take() {
            match hold.try_wait() {
                Ok(None) => {}
                Ok(Some(_)) => {
                    result = Err(anyhow::anyhow!("lost {} lease during QA", lease.resource))
                }
                Err(error) => result = Err(error.into()),
            }
            let _ = hold.kill().await;
        }
        let released = make(
            cwd,
            "lease-release",
            evidence,
            marker,
            &[("KIND", &lease.resource), ("LEASE", &lease.id)],
        )
        .await;
        match released {
            Ok(output) if output.status.success() => {}
            Ok(_) => result = Err(anyhow::anyhow!("lease-release {} failed", lease.resource)),
            Err(error) => result = Err(error),
        }
    }
    result
}
