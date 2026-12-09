//! Run the project Makefile’s Suite targets from a committed candidate.

mod make;
use super::{nmk_git, nmk_procs, nmk_qa, nmk_run_slots, nmk_spec};
use crate::nmk_socket::Progress;
use anyhow::{Context, Result, bail};
use make::Make;
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Why a Suite runs; recorded in each run's `meta.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    /// K's delivery gate on trunk + branch.
    Gate,
    /// K's self-check of its branch head (`gsdv nmk run`).
    Probe,
    /// Recheck of an accepted change on the moved trunk before it lands.
    Land,
}

/// Immutable inputs for one suite run, e.g. gate c84 on its squash candidate.
#[derive(Debug, Clone)]
pub struct Job {
    /// Workspace using its own store.
    pub workspace: PathBuf,
    /// Document path relative to the workspace.
    pub document: PathBuf,
    /// Stable leaf step ID.
    pub step: String,
    /// Change ID for evidence grouping.
    pub change: String,
    /// Why this run happens.
    pub purpose: Purpose,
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
    let mut result = attempt(repo, candidate, job, progress).await?;
    if result.report.verdict == nmk_qa::Verdict::Invalid {
        progress
            .send(format!("{}\nRetrying invalid Suite run once\n", result.summary()).as_bytes());
        if progress.is_cancelled() {
            bail!("Suite probe cancelled");
        }
        result = attempt(repo, candidate, job, progress).await?;
    }
    Ok(result)
}

/// Allocate one evidence directory, run the candidate and preserve a report even on error.
/// A contract violation of the project's Suite fails; any other error is Invalid.
async fn attempt(repo: &Path, candidate: &str, job: &Job, progress: &Progress) -> Result<Finished> {
    let run_id = format!("r{:032x}", rand::random::<u128>());
    let base = super::nmk_worktree::workspace_dir(&job.workspace);
    let evidence = base
        .as_ref()
        .map(|dir| dir.join("evidence").join(&job.change).join(&run_id))
        .unwrap_or_default();
    let outcome = async {
        let base = base.context("NMK store directory is unavailable")?;
        progress.send(
            format!(
                "Checking out {candidate} (evidence {})\n",
                evidence.display()
            )
            .as_bytes(),
        );
        run_candidate(repo, candidate, job, &run_id, &base, &evidence, progress).await
    }
    .await;
    let cancelled = progress.is_cancelled();
    let report = match outcome {
        Ok(report) => report,
        Err(error) => nmk_qa::Report {
            verdict: if error.downcast_ref::<nmk_qa::Violation>().is_some() {
                nmk_qa::Verdict::Failed
            } else {
                nmk_qa::Verdict::Invalid
            },
            cases: BTreeMap::new(),
            detail: format!("{error:#}"),
        },
    };
    if !evidence.as_os_str().is_empty() {
        let mut metadata = json!({
            "run_id": run_id, "purpose": job.purpose, "candidate": candidate,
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

/// A Suite slot with the candidate checked out in its reusable detached worktree.
struct Checkout {
    /// Slot reservation; dropping it lets the next queued run start.
    _slot: nmk_run_slots::Slot,
    /// Root of the detached worktree, e.g. `<store>/runs/r2`.
    tree: PathBuf,
}

impl Checkout {
    /// Wait for a free slot in FIFO order and check the candidate out there.
    /// Example: three parallel runs use r1, r2 and r3.
    async fn take(repo: &Path, candidate: &str, base: &Path, progress: &Progress) -> Result<Self> {
        progress.send(b"Waiting for a Suite worktree slot\n");
        let slot = progress.wait(nmk_run_slots::take()).await?;
        let runs = base.join("runs");
        let tree = runs.join(format!("r{}", slot.number));
        let tree_path = tree.to_str().context("QA checkout path is not UTF-8")?;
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
        Ok(Self { _slot: slot, tree })
    }
}

/// Run catalog and suites from the checked out source and evaluate the required cases.
/// A Suite that must wait for a resource gives its slot back meanwhile, so runs that do not
/// conflict go first; it checks out again once the resource is free.
async fn run_candidate(
    repo: &Path,
    candidate: &str,
    job: &Job,
    run_id: &str,
    base: &Path,
    evidence: &Path,
    progress: &Progress,
) -> Result<nmk_qa::Report> {
    let relative = job.workspace.strip_prefix(repo)?;
    tokio::fs::create_dir_all(evidence).await?;
    let mut checkout = Checkout::take(repo, candidate, base, progress).await?;
    let marker = nmk_procs::marker(&job.workspace, "suite", rand::random());
    let cwd = checkout.tree.join(relative);
    let make = Make {
        cwd: &cwd,
        evidence,
        marker: &marker,
        progress,
    };
    let document = tokio::fs::read_to_string(cwd.join(&job.document)).await?;
    let cases = nmk_spec::cases(&document, &job.step)?;
    let catalog = make.run("qa-catalog", &[], None).await?;
    tokio::fs::write(evidence.join("catalog.json"), &catalog.stdout).await?;
    tokio::fs::write(evidence.join("catalog.stderr.log"), &catalog.stderr).await?;
    if !catalog.status.success() {
        return Err(nmk_qa::Violation(format!(
            "qa-catalog failed: {}",
            String::from_utf8_lossy(&catalog.stderr).trim()
        ))
        .into());
    }
    let parsed: nmk_qa::Catalog = nmk_qa::decode_project(&catalog.stdout, "catalog")?;
    let suites = parsed.select(&job.step)?;
    let tree = nmk_git::git(&cwd, &["rev-parse", "HEAD^{tree}"], &[]).await?;
    cache_catalog(base, &tree, &catalog.stdout).await?;
    let mut results = Vec::new();
    for suite in suites {
        let claims = match nmk_run_slots::try_claims(suite) {
            Some(claims) => claims,
            None => {
                drop(checkout);
                for claim in &suite.resource_claims {
                    progress.send(
                        format!(
                            "Waiting for {} resource {} ({})\n",
                            claim.mode.as_str(),
                            claim.resource,
                            suite.name
                        )
                        .as_bytes(),
                    );
                }
                let claims = progress.wait(nmk_run_slots::claims(suite)).await?;
                checkout = Checkout::take(repo, candidate, base, progress).await?;
                claims
            }
        };
        let cwd = checkout.tree.join(relative);
        let make = Make {
            cwd: &cwd,
            evidence,
            marker: &marker,
            progress,
        };
        let report = run_suite(&make, suite, run_id, evidence).await;
        drop(claims);
        results.push((suite, report?));
    }
    Ok(nmk_qa::judge(&cases, &results)?)
}

/// Run one Suite under its project leases, e.g. exclusive desktop -> lease-acquire first.
async fn run_suite(
    make: &Make<'_>,
    suite: &nmk_qa::Suite,
    run_id: &str,
    evidence: &Path,
) -> Result<nmk_qa::RunResult> {
    let mut leases = Vec::new();
    let suite_id = format!("{run_id}-{}", suite.name);
    let build_error = evidence.join(format!("{}.build-error", suite.name));
    let build_error_value = build_error.to_str().context("invalid build error path")?;
    let run = async {
        let resources: BTreeSet<_> = suite
            .resource_claims
            .iter()
            .filter(|claim| claim.mode == nmk_qa::ClaimMode::Exclusive)
            .map(|claim| claim.resource.as_str())
            .collect();
        for resource in resources {
            make.acquire(resource, &mut leases).await?;
        }
        let mut env = vec![
            ("QA_RUN_ID", suite_id.as_str()),
            ("QA_SUITE", suite.name.as_str()),
            ("QA_SUITE_MODE", nmk_qa::SuiteMode::Controlled.as_str()),
            ("BUILD_ERROR_FILE", build_error_value),
        ];
        if let [lease] = leases.as_slice() {
            env.push(("LEASE", lease.id.as_str()));
        }
        let output = make.run("qa-run", &env, Some(&suite.name)).await?;
        if tokio::fs::try_exists(&build_error).await? {
            return Err(nmk_qa::Violation(format!(
                "qa-run {} reported a build error (see {}.build-error)",
                suite.name, suite.name
            ))
            .into());
        }
        if output.status.code().is_none() {
            bail!(
                "qa-run {} was killed (see {}.stderr.log)",
                suite.name,
                suite.name
            );
        }
        let archive = evidence.join("archive").join(&suite.name).join(&suite_id);
        let bytes = match tokio::fs::read(archive.join("result.json")).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(nmk_qa::Violation(format!(
                    "qa-run {} published no result.json",
                    suite.name
                ))
                .into());
            }
            Err(error) => return Err(error.into()),
        };
        let report: nmk_qa::RunResult = nmk_qa::decode_project(&bytes, "result")?;
        report.validate(suite, &suite_id)?;
        // GNU make reports any recipe error with status 2. A valid failed
        // archive distinguishes the runner's result from a broken recipe.
        if !output.status.success() && report.status == nmk_qa::Status::Passed {
            return Err(nmk_qa::Violation(format!(
                "qa-run {} failed after reporting success",
                suite.name
            ))
            .into());
        }
        Ok::<_, anyhow::Error>(report)
    }
    .await;
    make.release(leases).await?;
    run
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
