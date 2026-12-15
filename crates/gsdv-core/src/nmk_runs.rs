//! Run the project Makefile’s Suite targets from a committed candidate.

mod make;
use super::{nmk_contract, nmk_git, nmk_procs, nmk_run_slots, nmk_spec};
use crate::nmk_socket::Progress;
use anyhow::{Context, Result, bail};
use make::Make;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Why a Suite runs; recorded in each run's `meta.json` and in the ledger's `change.suite`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Repository the candidate belongs to; its root holds the Makefile, e.g. /w/svc/a.
    pub repo: PathBuf,
    /// Directory name of the repository under `runs/` (design 2.5), e.g. "a-1f2e3d4c".
    pub repo_key: String,
    /// Spec branch of the repository: the step's cases are read there, not from the
    /// candidate (a release line's documents may be old), e.g. "main".
    pub spec_branch: String,
    /// Step document relative to the repository root, e.g. "gsdv-spec/ps/p/t.md".
    pub document: PathBuf,
    /// Stable leaf step ID.
    pub step: String,
    /// Change ID for evidence grouping.
    pub change: String,
    /// Why this run happens.
    pub purpose: Purpose,
    /// The K's verdicts on the step's 实测 cases by full name (empty for a probe), e.g.
    /// {"marjie/r4p2": passed}.
    pub reported: BTreeMap<String, nmk_contract::Reported>,
}

/// The step's committed cases, read from the repository's spec branch (never the candidate).
/// Example: job for step marjie on release/1.0.0 -> [marjie/r4p2 (实测), …].
pub async fn step_cases(job: &Job) -> Result<Vec<nmk_spec::Case>> {
    let document = job
        .document
        .to_str()
        .context("step document path is not UTF-8")?;
    let spec = format!("refs/heads/{}:{document}", job.spec_branch);
    let document = String::from_utf8(nmk_git::git_raw(&job.repo, &["show", &spec], &[]).await?)?;
    nmk_spec::cases(&document, &job.step)
}

/// The report and its evidence location.
#[derive(Debug)]
pub struct Finished {
    /// Status and per-case assessment.
    pub report: nmk_contract::Report,
    /// Evidence directory: catalog, Suite logs, stdout and output directories.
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
    if result.report.verdict == nmk_contract::Verdict::Invalid {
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
        run_candidate(repo, candidate, job, &base, &evidence, progress).await
    }
    .await;
    let cancelled = progress.is_cancelled();
    let report = match outcome {
        Ok(report) => report,
        Err(error) => nmk_contract::Report {
            verdict: if error.downcast_ref::<nmk_contract::Violation>().is_some() {
                nmk_contract::Verdict::Failed
            } else {
                nmk_contract::Verdict::Invalid
            },
            cases: BTreeMap::new(),
            detail: format!("{error:#}"),
        },
    };
    // A run cancelled while still queued for a slot never got an evidence directory.
    if tokio::fs::try_exists(&evidence).await.unwrap_or(false) {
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
    /// Root of the detached worktree, e.g. `<store>/runs/a-1f2e3d4c/r2`.
    tree: PathBuf,
}

impl Checkout {
    /// Wait for a free slot in FIFO order (one pool for the workspace) and check the candidate
    /// out in that slot's directory of the repository, so each repository keeps its build
    /// caches. Example: three parallel runs of svc/a use runs/a-…/r1, r2 and r3.
    async fn take(
        repo: &Path,
        repo_key: &str,
        candidate: &str,
        base: &Path,
        progress: &Progress,
    ) -> Result<Self> {
        progress.send(b"Waiting for a Suite worktree slot\n");
        let slot = progress.wait(nmk_run_slots::take()).await?;
        let runs = base.join("runs").join(repo_key);
        let tree = runs.join(format!("r{}", slot.number));
        let tree_path = tree.to_str().context("Suite checkout path is not UTF-8")?;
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
/// conflict go first; it checks out again once the resource is free. A step whose cases are
/// all 实测 is judged from the K's verdicts alone: no checkout, no Makefile.
async fn run_candidate(
    repo: &Path,
    candidate: &str,
    job: &Job,
    base: &Path,
    evidence: &Path,
    progress: &Progress,
) -> Result<nmk_contract::Report> {
    let cases = step_cases(job).await?;
    // Only the cases a Suite judges reach the Catalog; 实测 cases take the K's verdicts.
    let suite_cases: Vec<_> = cases
        .iter()
        .filter(|case| !case.reported)
        .cloned()
        .collect();
    if !cases.is_empty() && suite_cases.is_empty() {
        tokio::fs::create_dir_all(evidence).await?;
        progress.send(
            "Every case is 实测: judging the K's reported verdicts, no Suite runs\n".as_bytes(),
        );
        return Ok(nmk_contract::judge(&cases, &[], &job.reported));
    }
    let mut checkout = Checkout::take(repo, &job.repo_key, candidate, base, progress).await?;
    tokio::fs::create_dir_all(evidence).await?;
    progress.send(
        format!(
            "Checking out {candidate} (evidence {})\n",
            evidence.display()
        )
        .as_bytes(),
    );
    let marker = nmk_procs::marker(&job.workspace, "suite", rand::random());
    let cwd = checkout.tree.clone();
    let make = Make {
        cwd: &cwd,
        evidence,
        marker: &marker,
        progress,
    };
    let catalog = make.run(nmk_contract::CATALOG_TARGET, &[], None).await?;
    tokio::fs::write(evidence.join("catalog.json"), &catalog.stdout).await?;
    tokio::fs::write(evidence.join("catalog.stderr.log"), &catalog.stderr).await?;
    let stdout = completed(&catalog, nmk_contract::CATALOG_TARGET)?;
    let parsed: nmk_contract::Catalog = nmk_contract::decode_project(stdout, "catalog")?;
    let suites = parsed.select(&suite_cases)?;
    let tree = nmk_git::git(&cwd, &["rev-parse", "HEAD^{tree}"], &[]).await?;
    cache_catalog(base, &tree, stdout).await?;
    let mut results = Vec::new();
    for suite in suites {
        let claims = match nmk_run_slots::try_claims(suite) {
            Some(claims) => claims,
            None => {
                drop(checkout);
                for resource in &suite.exclusive {
                    progress.send(
                        format!(
                            "Waiting for exclusive resource {resource} ({})\n",
                            suite.name
                        )
                        .as_bytes(),
                    );
                }
                let claims = progress.wait(nmk_run_slots::claims(suite)).await?;
                checkout = Checkout::take(repo, &job.repo_key, candidate, base, progress).await?;
                claims
            }
        };
        let cwd = checkout.tree.clone();
        let make = Make {
            cwd: &cwd,
            evidence,
            marker: &marker,
            progress,
        };
        let report = run_suite(&make, suite, evidence).await;
        drop(claims);
        results.push((suite, report?));
    }
    Ok(nmk_contract::judge(&cases, &results, &job.reported))
}

/// The stdout of an entry that ran to the end, by its exit code: 2 (input rejected) fails the
/// run as a contract violation; any other failure is an environment error (Invalid).
/// Example: `make: *** [nmk-run] Error 2` after "NMK_SUITE is required" -> Violation.
fn completed<'a>(output: &'a std::process::Output, target: &str) -> Result<&'a [u8]> {
    match make::exit(output) {
        nmk_contract::Exit::Completed => Ok(&output.stdout),
        nmk_contract::Exit::Rejected => Err(nmk_contract::Violation(format!(
            "{target} rejected its input (exit {}): {}",
            nmk_contract::EXIT_REJECTED,
            make::stderr_detail(output)
        ))
        .into()),
        nmk_contract::Exit::NoResult => bail!(
            "{target} produced no result ({}): {}",
            output.status,
            make::stderr_detail(output)
        ),
    }
}

/// Run one Suite under its project leases, e.g. exclusive desktop -> lease-acquire first.
/// Its evidence goes to `<evidence>/output/<suite>`, its stdout to `<suite>.stdout.json`.
async fn run_suite(
    make: &Make<'_>,
    suite: &nmk_contract::Suite,
    evidence: &Path,
) -> Result<nmk_contract::RunResult> {
    let mut leases = Vec::new();
    let output_dir = evidence.join("output").join(&suite.name);
    let run = async {
        tokio::fs::create_dir_all(&output_dir).await?;
        let output_value = output_dir.to_str().context("evidence path is not UTF-8")?;
        // Acquire in name order like the local claims, so two Suites never wait on each other.
        let resources: BTreeSet<_> = suite.exclusive.iter().map(String::as_str).collect();
        for resource in resources {
            make.acquire(resource, &mut leases).await?;
        }
        let lease_ids = suite
            .exclusive
            .iter()
            .filter_map(|resource| leases.iter().find(|lease| &lease.resource == resource))
            .map(|lease| lease.id.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let mut env = vec![
            (nmk_contract::ENV_SUITE, suite.name.as_str()),
            (nmk_contract::ENV_OUTPUT_DIR, output_value),
        ];
        if !lease_ids.is_empty() {
            env.push((nmk_contract::ENV_LEASE, lease_ids.as_str()));
        }
        let output = make
            .run(nmk_contract::RUN_TARGET, &env, Some(&suite.name))
            .await?;
        tokio::fs::write(
            evidence.join(format!("{}.stdout.json", suite.name)),
            &output.stdout,
        )
        .await?;
        let stdout = completed(
            &output,
            &format!("{} {}", nmk_contract::RUN_TARGET, suite.name),
        )?;
        // From here the Suite's own output is judged: breaking the contract fails it.
        Ok::<_, anyhow::Error>(nmk_contract::decode_project(stdout, "nmk-run result")?)
    }
    .await;
    make.release(leases).await?;
    run
}

/// Resolve the Catalog for a precise source tree, e.g. a candidate that later became trunk.
pub async fn cached_catalog(base: &Path, tree: &str) -> Option<nmk_contract::Catalog> {
    let bytes = tokio::fs::read(base.join("catalog").join(format!("{tree}.json")))
        .await
        .ok()?;
    nmk_contract::decode(&bytes, "cached catalog").ok()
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
