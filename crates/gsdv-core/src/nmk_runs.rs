//! Run the project Makefile’s Suite targets from a committed candidate.

mod make;
use super::{nmk_git, nmk_procs, nmk_qa, nmk_run_slots, nmk_spec};
use crate::nmk_socket::Progress;
use anyhow::{Context, Result, bail};
use make::Make;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Immutable inputs for one suite run, e.g. gate c84 on its squash candidate.
#[derive(Debug, Clone)]
pub struct Job {
    /// Workspace using its own store and local QA history.
    pub workspace: PathBuf,
    /// Document path relative to the workspace.
    pub document: PathBuf,
    /// Stable leaf step ID.
    pub step: String,
    /// Change ID for evidence grouping.
    pub change: String,
    /// Run purpose for the evidence manifest.
    pub purpose: crate::nmk_suite_run::SuitePurpose,
}

/// The report and its evidence location.
#[derive(Debug)]
pub struct Finished {
    /// Status and per-case assessment.
    pub report: nmk_qa::Report,
    /// Evidence directory containing the published archives.
    pub evidence: PathBuf,
}

impl Finished {
    /// Summarize observed failures and evidence, e.g. `Failed: marjie/k3f9 […]; evidence …`.
    pub fn summary(&self) -> String {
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
pub async fn execute(
    repo: &Path,
    candidate: &str,
    job: &Job,
    progress: &Progress,
) -> Result<Finished> {
    progress.send(b"Waiting for a Suite worktree slot\n").await;
    let slot = progress.wait(nmk_run_slots::take()).await?;
    let mut result = attempt(repo, candidate, job, slot.number, progress).await?;
    if result.report.verdict == nmk_qa::Verdict::Invalid {
        progress
            .send(format!("{}\nRetrying invalid Suite run once\n", result.summary()).as_bytes())
            .await;
        if progress.is_cancelled() {
            bail!("Suite probe cancelled");
        }
        result = attempt(repo, candidate, job, slot.number, progress).await?;
    }
    Ok(result)
}

/// Allocate one evidence directory, prepare the checkout and preserve a report even on error.
async fn attempt(
    repo: &Path,
    candidate: &str,
    job: &Job,
    slot: usize,
    progress: &Progress,
) -> Result<Finished> {
    let run_id = format!("r{:032x}", rand::random::<u128>());
    let base = super::nmk_worktree::workspace_dir(&job.workspace);
    let evidence = base
        .as_ref()
        .map(|dir| dir.join("evidence").join(&job.change).join(&run_id))
        .unwrap_or_default();
    let outcome = async {
        let base = base.context("NMK store directory is unavailable")?;
        progress
            .send(
                format!(
                    "Checking out {candidate} (evidence {})\n",
                    evidence.display()
                )
                .as_bytes(),
            )
            .await;
        run_candidate(
            repo, candidate, job, &run_id, &base, &evidence, slot, progress,
        )
        .await
    }
    .await;
    let cancelled = progress.is_cancelled();
    let report = match outcome {
        Ok(report) => report,
        Err(error) => nmk_qa::Report {
            verdict: nmk_qa::Verdict::Invalid,
            cases: BTreeMap::new(),
            detail: format!("{error:#}"),
        },
    };
    if !evidence.as_os_str().is_empty() {
        let mut metadata = json!({
            "run_id": run_id, "purpose": job.purpose.as_str(), "candidate": candidate,
            "change": job.change, "step": job.step, "assessment": report,
        });
        if cancelled {
            metadata["assessment"] = json!({"verdict":"cancelled","detail":report.detail});
        }
        if let Err(error) = tokio::fs::write(evidence.join("meta.json"), metadata.to_string()).await
        {
            log::warn!("cannot record NMK suite evidence: {error}");
        }
    }
    if cancelled {
        bail!("Suite probe cancelled");
    }
    Ok(Finished { report, evidence })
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
    progress: &Progress,
) -> Result<nmk_qa::Report> {
    let relative = job.workspace.strip_prefix(repo)?;
    let runs = base.join("runs");
    let tree = runs.join(format!("r{slot}"));
    let tree_path = tree.to_str().context("QA checkout path is not UTF-8")?;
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
    }
    let cwd = tree.join(relative);
    let marker = nmk_procs::marker(&job.workspace, "suite", rand::random());
    let make = Make {
        cwd: &cwd,
        evidence,
        marker: &marker,
        progress,
    };
    run_make(&make, job, run_id, base).await
}

/// Execute the project contract from the checked out source and evaluate the required cases.
async fn run_make(make: &Make<'_>, job: &Job, run_id: &str, base: &Path) -> Result<nmk_qa::Report> {
    let (cwd, evidence, progress) = (make.cwd, make.evidence, make.progress);
    let document = tokio::fs::read_to_string(cwd.join(&job.document)).await?;
    let cases = nmk_spec::cases(&document, &job.step)?;
    let catalog = make.run("qa-catalog", &[], None).await?;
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
        let prepared = make
            .run("qa-prepare", &[("QA_CAMPAIGN_ID", run_id)], None)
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
    let bundle_value = bundle.to_str().context("invalid QA bundle path")?;
    let mut results = Vec::new();
    for suite in suites {
        for claim in &suite.resource_claims {
            progress
                .send(
                    format!(
                        "Waiting for {} resource {} ({})\n",
                        claim.mode, claim.resource, suite.name
                    )
                    .as_bytes(),
                )
                .await;
        }
        let _claims = progress.wait(nmk_run_slots::claims(suite)).await?;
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
                make.acquire(resource, &mut leases).await?;
            }
            let mut env = vec![
                ("QA_RUN_ID", suite_id.as_str()),
                ("QA_SUITE", suite.name.as_str()),
                ("QA_SUITE_MODE", suite.mode.as_str()),
                ("QA_RUNTIME_PROFILE", suite.runtime_profile.as_str()),
                ("QA_HISTORY_DIR", history_value),
                ("BUILD_ERROR_FILE", build_error_value),
            ];
            if tokio::fs::try_exists(&bundle).await? {
                env.push(("QA_BUNDLE_DIR", bundle_value));
            }
            if let [lease] = leases.as_slice() {
                env.push(("LEASE", lease.id.as_str()));
            }
            let output = make.run("qa-run", &env, Some(&suite.name)).await?;
            if output.status.code().is_none() || tokio::fs::try_exists(&build_error).await? {
                bail!(
                    "qa-run {} did not complete (see {}.stderr.log)",
                    suite.name,
                    suite.name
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
        make.release(leases).await?;
        let report = run?;
        results.push((suite, report));
    }
    let report = nmk_qa::judge(&cases, &results)?;
    if job.purpose != crate::nmk_suite_run::SuitePurpose::Probe
        && report.verdict == nmk_qa::Verdict::Passed
    {
        for (suite, run) in &results {
            let archive = evidence.join("archive").join(&suite.name).join(&run.run_id);
            let destination = history.join(&suite.name).join(&run.run_id);
            publish_history(&archive, &destination).await?;
        }
    }
    Ok(report)
}

/// Resolve the Catalog for a precise source tree, e.g. a candidate that later became trunk.
pub async fn cached_catalog(base: &Path, tree: &str) -> Option<nmk_qa::Catalog> {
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
