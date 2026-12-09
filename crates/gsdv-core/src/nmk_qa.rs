//! Read the project Makefile’s catalog and evaluate its per-case results.

use super::nmk_spec::Case;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Performance assertion that carries a benchmark case's document target.
const TARGET_ASSERTION: &str = "nmk-target";
/// Selection tag prefix of a step's Suites, e.g. `nmk:marjie`.
const STEP_TAG: &str = "nmk:";

/// A Suite or its results break the Makefile contract; the delivery fails, unlike an
/// environment fault that is retried as Invalid. Example: two business Suites for one step.
#[derive(Debug)]
pub struct Violation(pub String);

impl std::fmt::Display for Violation {
    /// Print the reason, e.g. "invalid local Suite nmk-a".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Violation {}

/// Build a contract violation, e.g. `violation(format!("bad {x}"))?`.
fn violation<T>(reason: String) -> Result<T, Violation> {
    Err(Violation(reason))
}

/// The scheduling fields from the project's Catalog, e.g. schema 1 with one controlled Suite.
#[derive(Debug, Deserialize)]
pub struct Catalog {
    /// Wire format version.
    pub schema_version: u32,
    /// Registered Suites in Catalog order.
    pub suites: Vec<Suite>,
}

/// Category of a Suite; a case with a target needs a benchmark Suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SuiteKind {
    /// Correctness cases.
    Business,
    /// Performance cases with a target.
    Benchmark,
    /// Any other category; such a Suite is invalid for NMK.
    #[serde(other)]
    Unsupported,
}

impl SuiteKind {
    /// Catalog spelling, e.g. Benchmark -> "benchmark".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Business => "business",
            Self::Benchmark => "benchmark",
            Self::Unsupported => "unsupported",
        }
    }
}

/// Where a Suite runs; NMK only runs local controlled Suites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SuiteMode {
    /// Runs on this machine under the Makefile's control.
    Controlled,
    /// Any other mode, skipped by NMK.
    #[serde(other)]
    Other,
}

impl SuiteMode {
    /// Catalog spelling and `QA_SUITE_MODE` value, e.g. Controlled -> "controlled".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Controlled => "controlled",
            Self::Other => "other",
        }
    }
}

/// Ownership of a claimed resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaimMode {
    /// Several Suites may hold it together.
    Shared,
    /// One Suite holds it alone, through the project's lease targets.
    Exclusive,
    /// Any other mode makes the Suite invalid.
    #[serde(other)]
    Unsupported,
}

impl ClaimMode {
    /// Catalog spelling, e.g. Exclusive -> "exclusive".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Exclusive => "exclusive",
            Self::Unsupported => "unsupported",
        }
    }
}

/// One Suite definition, e.g. `nmk-marjie` with Feature `marjie/k3f9`.
#[derive(Debug, Deserialize)]
pub struct Suite {
    /// Selector and archive path segment.
    pub name: String,
    /// Suite category.
    pub kind: SuiteKind,
    /// Runtime execution mode.
    pub mode: SuiteMode,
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
pub struct ResourceClaim {
    /// Resource identifier used by the project's lease targets.
    pub resource: String,
    /// Shared or exclusive ownership.
    pub mode: ClaimMode,
}

/// Status of a run, a round or a Feature in result.json.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Everything held.
    Passed,
    /// Something failed.
    Failed,
    /// Result is doubtful; treated as a failure.
    Suspect,
    /// The runner did not produce a usable result, e.g. "error".
    #[serde(other)]
    Unusable,
}

impl Status {
    /// result.json spelling, e.g. Suspect -> "suspect".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Suspect => "suspect",
            Self::Unusable => "unusable",
        }
    }
}

/// The project-written result, e.g. one passed run with two measured rounds.
#[derive(Debug, Deserialize)]
pub struct RunResult {
    /// Wire format version.
    pub schema_version: u32,
    /// Requested run identifier.
    pub run_id: String,
    /// Overall project status.
    pub status: Status,
    /// Optional infrastructure or execution detail.
    #[serde(default)]
    pub error: String,
    /// Warmup and measured rounds.
    #[serde(default)]
    pub rounds: Vec<Round>,
}

/// One round of Feature outcomes.
#[derive(Debug, Deserialize)]
pub struct Round {
    /// Stable index within a run.
    pub index: u32,
    /// False for warmup rounds.
    pub measured: bool,
    /// Overall result for the round.
    pub status: Status,
    /// Outcomes in Feature execution order.
    #[serde(default)]
    pub features: Vec<Feature>,
}

/// Observable outcome of one requested Feature.
#[derive(Debug, Deserialize)]
pub struct Feature {
    /// Catalog name, e.g. `marjie/k3f9`.
    pub name: String,
    /// Measured status.
    pub status: Status,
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
pub struct Assertion {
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
pub enum Verdict {
    /// Every measured result satisfied the requirement.
    Passed,
    /// A measured result or target failed, or the Suite broke the contract.
    Failed,
    /// The project does not provide a local Feature for the case.
    Missing,
    /// The environment did not let the run produce a result.
    Invalid,
}

/// The gate's per-case details and metadata.
#[derive(Debug, Serialize)]
pub struct Report {
    /// Aggregate gate status.
    pub verdict: Verdict,
    /// Case verdicts and diagnostics, keyed by Feature name.
    pub cases: BTreeMap<String, CaseReport>,
    /// Environment or coverage detail when it applies to the entire run.
    pub detail: String,
}

/// Measured results for one case.
#[derive(Debug, Serialize)]
pub struct CaseReport {
    /// Case verdict.
    pub verdict: Verdict,
    /// The first failure or missing reason.
    pub detail: String,
    /// Metrics observed on measured rounds.
    pub metrics: Vec<serde_json::Value>,
}

impl Catalog {
    /// Select compatible local Suites for one step, e.g. `marjie` -> `nmk-marjie`.
    pub fn select(&self, step: &str) -> Result<Vec<&Suite>, Violation> {
        if self.schema_version != 1 {
            return violation("unsupported QA Catalog schema".into());
        }
        let tag = format!("{STEP_TAG}{step}");
        let mut selected = BTreeMap::new();
        for suite in self.suites.iter().filter(|suite| suite.tags.contains(&tag)) {
            if suite.mode != SuiteMode::Controlled || !suite.ssh_targets.is_empty() {
                continue;
            }
            if suite.kind == SuiteKind::Unsupported
                || suite.measured_rounds == 0
                || !safe_segment(&suite.name)
                || suite.resource_claims.iter().any(|claim| {
                    !safe_segment(&claim.resource) || claim.mode == ClaimMode::Unsupported
                })
            {
                return violation(format!("invalid local Suite {}", suite.name));
            }
            if selected.insert(suite.kind, suite).is_some() {
                return violation(format!(
                    "more than one {} Suite for {step}",
                    suite.kind.as_str()
                ));
            }
        }
        Ok(selected.into_values().collect())
    }
}

impl RunResult {
    /// Validate run identity and measured round evidence, e.g. reused output -> violation.
    pub fn validate(&self, suite: &Suite, run_id: &str) -> Result<(), Violation> {
        if self.schema_version != 1 || self.run_id != run_id {
            return violation(format!(
                "{} returned a result for another run or schema",
                suite.name
            ));
        }
        if self.status == Status::Unusable {
            return violation(format!(
                "{} returned no usable result: {}",
                suite.name, self.error
            ));
        }
        let mut indexes = std::collections::BTreeSet::new();
        if self
            .rounds
            .iter()
            .filter(|round| round.measured)
            .any(|round| !indexes.insert(round.index) || round.status == Status::Unusable)
            || indexes.len() != suite.measured_rounds
        {
            return violation(format!("{} returned invalid measured rounds", suite.name));
        }
        Ok(())
    }
}

/// Check case coverage and measured results, e.g. a missing Feature blocks the gate.
pub fn judge(cases: &[Case], runs: &[(&Suite, RunResult)]) -> Result<Report, Violation> {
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
        let kind = case.kind();
        let assessment = match runs
            .iter()
            .find(|(suite, _)| suite.kind == kind && suite.features.contains(&case.feature))
        {
            Some((suite, result)) => assess(case, suite, result)?,
            None => CaseReport {
                verdict: Verdict::Missing,
                detail: format!(
                    "no local controlled {} Suite with this Feature",
                    kind.as_str()
                ),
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
fn assess(case: &Case, suite: &Suite, result: &RunResult) -> Result<CaseReport, Violation> {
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
            if round.status != Status::Passed {
                report.verdict = Verdict::Failed;
                if report.detail.is_empty() {
                    report.detail =
                        format!("round {} stopped before {}", round.index, case.feature);
                }
                continue;
            }
            return violation(format!(
                "{} omitted {} from a passed round",
                suite.name, case.feature
            ));
        };
        if matches.next().is_some() {
            return violation(format!(
                "{} repeated {} within round {}",
                suite.name, case.feature, round.index
            ));
        }
        report.metrics.extend(feature.metrics.iter().cloned());
        let failure = match feature.status {
            Status::Passed => None,
            Status::Failed | Status::Suspect => Some(
                feature
                    .assertions
                    .iter()
                    .chain(&feature.performance_assertions)
                    .find(|assertion| !assertion.passed)
                    .map_or_else(
                        || feature.status.as_str().to_owned(),
                        |assertion| format!("{}: {}", assertion.name, assertion.message),
                    ),
            ),
            Status::Unusable => {
                return violation(format!("invalid Feature status for {}", case.feature));
            }
        };
        let target_failure = case.target.as_ref().and_then(|target| {
            match feature
                .performance_assertions
                .iter()
                .find(|assertion| assertion.name == TARGET_ASSERTION)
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
pub fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// Parse one QA JSON document, e.g. Catalog with trailing whitespace.
pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8], label: &str) -> Result<T> {
    serde_json::from_slice(bytes).with_context(|| format!("invalid {label} JSON"))
}

/// Parse a document the project's Suite wrote; a broken one is a contract violation.
/// Example: result.json without `run_id` -> Violation.
pub fn decode_project<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    label: &str,
) -> Result<T, Violation> {
    serde_json::from_slice(bytes)
        .map_err(|error| Violation(format!("invalid {label} JSON: {error}")))
}
