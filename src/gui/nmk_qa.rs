//! Read the project Makefile’s catalog and evaluate its per-case results.

use super::nmk_spec::Case;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The scheduling fields from the project's Catalog, e.g. schema 1 with one controlled Suite.
#[derive(Debug, Deserialize)]
pub(crate) struct Catalog {
    /// Wire format version.
    pub schema_version: u32,
    /// History namespace used by the project.
    pub project: String,
    /// Registered Suites in Catalog order.
    pub suites: Vec<Suite>,
    /// Requests one `qa-prepare` before any Suite.
    #[serde(default)]
    pub campaign_prepare: bool,
}

/// One Suite definition, e.g. `nmk-marjie` with Feature `marjie/k3f9`.
#[derive(Debug, Deserialize)]
pub(crate) struct Suite {
    /// Selector and archive path segment.
    pub name: String,
    /// Suite category, business or benchmark.
    pub kind: String,
    /// Runtime execution mode.
    pub mode: String,
    /// Runtime configuration passed to the Makefile.
    #[serde(default)]
    pub runtime_profile: String,
    /// Selection tags, including `nmk:marjie`.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Claims that must be held while the Suite runs.
    #[serde(default)]
    pub resource_claims: Vec<ResourceClaim>,
    /// Remote execution targets declared by the Makefile.
    #[serde(default)]
    pub ssh_targets: Vec<String>,
    /// Number of rounds eligible for acceptance.
    pub measured_rounds: usize,
    /// Stable Feature names from the Catalog.
    pub features: Vec<String>,
}

/// A framework resource claim, e.g. exclusive desktop.
#[derive(Debug, Deserialize)]
pub(crate) struct ResourceClaim {
    /// Resource identifier used by the project's lease targets.
    pub resource: String,
    /// Shared or exclusive ownership.
    pub mode: String,
}

/// The project-written result, e.g. one passed run with two measured rounds.
#[derive(Debug, Deserialize)]
pub(crate) struct RunResult {
    /// Wire format version.
    pub schema_version: u32,
    /// Requested run identifier.
    pub run_id: String,
    /// Overall project status.
    pub status: String,
    /// Optional infrastructure or execution detail.
    #[serde(default)]
    pub error: String,
    /// Warmup and measured rounds.
    #[serde(default)]
    pub rounds: Vec<Round>,
}

/// One round of Feature outcomes.
#[derive(Debug, Deserialize)]
pub(crate) struct Round {
    /// Stable index within a run.
    pub index: u32,
    /// False for warmup rounds.
    pub measured: bool,
    /// Overall result for the round.
    pub status: String,
    /// Outcomes in Feature execution order.
    #[serde(default)]
    pub features: Vec<Feature>,
}

/// Observable outcome of one requested Feature.
#[derive(Debug, Deserialize)]
pub(crate) struct Feature {
    /// Catalog name, e.g. `marjie/k3f9`.
    pub name: String,
    /// Measured status.
    pub status: String,
    /// Correctness assertions.
    #[serde(default)]
    pub assertions: Vec<Assertion>,
    /// Performance assertions, including the document target.
    #[serde(default)]
    pub performance_assertions: Vec<Assertion>,
    /// Metrics for review summaries.
    #[serde(default)]
    pub metrics: Vec<serde_json::Value>,
}

/// One named assertion in result.json.
#[derive(Debug, Deserialize)]
pub(crate) struct Assertion {
    /// Assertion identifier.
    pub name: String,
    /// Whether the condition held.
    pub passed: bool,
    /// Human-readable observation.
    #[serde(default)]
    pub message: String,
}

/// A case, suite gate, or infrastructure verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Verdict {
    /// Every measured result satisfied the requirement.
    Passed,
    /// A measured result or target failed.
    Failed,
    /// The project does not provide a local Feature for the case.
    Missing,
    /// The run did not produce valid execution evidence.
    Invalid,
}

/// The gate's per-case details and metadata.
#[derive(Debug, Serialize)]
pub(crate) struct Report {
    /// Aggregate gate status.
    pub verdict: Verdict,
    /// Case verdicts and diagnostics, keyed by Feature name.
    pub cases: BTreeMap<String, CaseReport>,
    /// Environment or coverage detail when it applies to the entire run.
    pub detail: String,
}

/// Measured evidence for one case.
#[derive(Debug, Serialize)]
pub(crate) struct CaseReport {
    /// Case verdict.
    pub verdict: Verdict,
    /// The first failure or missing reason.
    pub detail: String,
    /// Metrics observed on measured rounds.
    pub metrics: Vec<serde_json::Value>,
}

impl Catalog {
    /// Select compatible local Suites for one step, e.g. `marjie` -> `nmk-marjie`.
    pub fn select(&self, step: &str) -> Result<Vec<&Suite>> {
        if self.schema_version != 1 || self.project.trim().is_empty() {
            bail!("unsupported or incomplete QA Catalog");
        }
        let tag = format!("nmk:{step}");
        let mut selected = BTreeMap::new();
        for suite in self.suites.iter().filter(|suite| suite.tags.contains(&tag)) {
            if suite.mode != "controlled" || !suite.ssh_targets.is_empty() {
                continue;
            }
            if !matches!(suite.kind.as_str(), "business" | "benchmark")
                || suite.measured_rounds == 0
                || !safe_segment(&suite.name)
                || suite.resource_claims.iter().any(|claim| {
                    !safe_segment(&claim.resource)
                        || !matches!(claim.mode.as_str(), "shared" | "exclusive")
                })
            {
                bail!("invalid local Suite {}", suite.name);
            }
            if selected.insert(&suite.kind, suite).is_some() {
                bail!("more than one {} Suite for {step}", suite.kind);
            }
        }
        Ok(selected.into_values().collect())
    }
}

impl RunResult {
    /// Validate run identity and measured round evidence, e.g. reused output -> invalid.
    pub fn validate(&self, suite: &Suite, run_id: &str) -> Result<()> {
        if self.schema_version != 1 || self.run_id != run_id {
            bail!("{} returned a result for another run or schema", suite.name);
        }
        if !matches!(self.status.as_str(), "passed" | "failed" | "suspect") {
            bail!("{} returned {}: {}", suite.name, self.status, self.error);
        }
        let mut indexes = std::collections::BTreeSet::new();
        if self
            .rounds
            .iter()
            .filter(|round| round.measured)
            .any(|round| {
                !indexes.insert(round.index)
                    || !matches!(round.status.as_str(), "passed" | "failed" | "suspect")
            })
            || indexes.len() != suite.measured_rounds
        {
            bail!("{} returned invalid measured rounds", suite.name);
        }
        Ok(())
    }
}

/// Check case coverage and measured results, e.g. a missing Feature blocks the gate.
pub(crate) fn judge(cases: &[Case], runs: &[(&Suite, RunResult)]) -> Result<Report> {
    let mut report = Report {
        verdict: Verdict::Passed,
        cases: BTreeMap::new(),
        detail: String::new(),
    };
    if cases.is_empty() {
        report.verdict = Verdict::Missing;
        report.detail = "step has no committed verification cases".into();
        return Ok(report);
    }
    for case in cases {
        let kind = if case.target.is_some() {
            "benchmark"
        } else {
            "business"
        };
        let assessment = match runs
            .iter()
            .find(|(suite, _)| suite.kind == kind && suite.features.contains(&case.feature))
        {
            Some((suite, result)) => assess(case, suite, result)?,
            None => CaseReport {
                verdict: Verdict::Missing,
                detail: format!("no local controlled {kind} Suite with this Feature"),
                metrics: Vec::new(),
            },
        };
        if report.verdict == Verdict::Passed || assessment.verdict == Verdict::Failed {
            report.verdict = assessment.verdict;
        }
        report.cases.insert(case.feature.clone(), assessment);
    }
    Ok(report)
}

/// Judge the same Feature on every measured round, preserving the first failure.
fn assess(case: &Case, suite: &Suite, result: &RunResult) -> Result<CaseReport> {
    let mut report = CaseReport {
        verdict: Verdict::Passed,
        detail: String::new(),
        metrics: Vec::new(),
    };
    for round in result.rounds.iter().filter(|round| round.measured) {
        let mut matches = round
            .features
            .iter()
            .filter(|feature| feature.name == case.feature);
        let Some(feature) = matches.next() else {
            if round.status != "passed" {
                report.verdict = Verdict::Failed;
                if report.detail.is_empty() {
                    report.detail =
                        format!("round {} stopped before {}", round.index, case.feature);
                }
                continue;
            }
            bail!(
                "{} omitted {} from a passed round",
                suite.name,
                case.feature
            );
        };
        if matches.next().is_some() {
            bail!(
                "{} repeated {} within round {}",
                suite.name,
                case.feature,
                round.index
            );
        }
        report.metrics.extend(feature.metrics.iter().cloned());
        let failure = match feature.status.as_str() {
            "passed" => None,
            "failed" | "suspect" => Some(
                feature
                    .assertions
                    .iter()
                    .chain(&feature.performance_assertions)
                    .find(|assertion| !assertion.passed)
                    .map_or_else(
                        || feature.status.clone(),
                        |assertion| format!("{}: {}", assertion.name, assertion.message),
                    ),
            ),
            _ => bail!("invalid Feature status for {}", case.feature),
        };
        let target_failure = case.target.as_ref().and_then(|target| {
            match feature
                .performance_assertions
                .iter()
                .find(|assertion| assertion.name == "nmk-target")
            {
                Some(assertion) if assertion.message.contains(target) && assertion.passed => None,
                Some(assertion) if assertion.message.contains(target) => {
                    Some(assertion.message.clone())
                }
                _ => Some(format!("target mismatch: {target}")),
            }
        });
        if let Some(failure) = target_failure.or(failure) {
            report.verdict = Verdict::Failed;
            if report.detail.is_empty() {
                report.detail = failure;
            }
        }
    }
    Ok(report)
}

/// A protocol identifier usable as a child path, e.g. `nmk-marjie` -> true.
pub(crate) fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// Parse one QA JSON document, e.g. Catalog with trailing whitespace.
pub(crate) fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8], label: &str) -> Result<T> {
    serde_json::from_slice(bytes).with_context(|| format!("invalid {label} JSON"))
}
