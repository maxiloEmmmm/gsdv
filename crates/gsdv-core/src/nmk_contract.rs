//! gsdv's Suite contract with a project Makefile (docs/nmk-suite-contract.md): parse the
//! Catalog of `nmk-catalog` and the result of `nmk-run`, then judge each step case.

use super::nmk_spec::Case;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Makefile target that prints the Catalog.
pub const CATALOG_TARGET: &str = "nmk-catalog";
/// Makefile target that runs one Suite and prints its result.
pub const RUN_TARGET: &str = "nmk-run";
/// Prefix of the variables gsdv passes; inherited ones are cleared first, e.g. a stray NMK_SUITE.
pub const ENV_PREFIX: &str = "NMK_";
/// Suite name for `nmk-run`, e.g. `keyboard`.
pub const ENV_SUITE: &str = "NMK_SUITE";
/// Empty evidence directory of this run, outside the repository.
pub const ENV_OUTPUT_DIR: &str = "NMK_OUTPUT_DIR";
/// Held lease IDs in the Suite's `exclusive` order, space-separated, e.g. `l1` or `l1 l2`.
pub const ENV_LEASE: &str = "NMK_LEASE";
/// Entry exit code: it ran to the end; pass or fail is in the result.
pub const EXIT_COMPLETED: i32 = 0;
/// Entry exit code: a required input is missing or invalid.
pub const EXIT_REJECTED: i32 = 2;

/// What an entry's exit code means for the run, e.g. 2 -> Rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// Exit 0: stdout holds the one JSON document.
    Completed,
    /// Exit 2: the entry refused its input; the run fails.
    Rejected,
    /// Any other code or a signal: no result; the run is invalid and retried once.
    NoResult,
}

impl Exit {
    /// Classify an entry's own exit code, e.g. Some(2) -> Rejected, None (killed) -> NoResult.
    pub fn from_code(code: Option<i32>) -> Self {
        match code {
            Some(EXIT_COMPLETED) => Self::Completed,
            Some(EXIT_REJECTED) => Self::Rejected,
            _ => Self::NoResult,
        }
    }
}

/// A Suite or its output breaks the contract; the run fails, unlike an environment fault
/// that is retried as Invalid. Example: two Suites declare the same case.
#[derive(Debug)]
pub struct Violation(pub String);

impl std::fmt::Display for Violation {
    /// Print the reason, e.g. "Suite name `a b` is not a safe identifier".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Violation {}

/// Build a contract violation, e.g. `violation(format!("bad {x}"))?`.
fn violation<T>(reason: String) -> Result<T, Violation> {
    Err(Violation(reason))
}

/// stdout of `nmk-catalog`, e.g. `{"suites":[{"name":"keyboard","cases":["aaaaaa/k3f9"]}]}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// Every Suite of the project, in Catalog order.
    pub suites: Vec<Suite>,
}

/// One runnable Suite, e.g. `keyboard` covering `aaaaaa/k3f9` on the exclusive `desktop`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suite {
    /// Value of `NMK_SUITE`; a safe path segment.
    pub name: String,
    /// Step cases it reports, each `<step>/<case>`.
    pub cases: Vec<String>,
    /// Resources it holds alone through the project's lease targets, e.g. ["desktop"].
    #[serde(default)]
    pub exclusive: Vec<String>,
}

/// stdout of `nmk-run`, e.g. `{"cases":{"aaaaaa/k3f9":{"status":"passed"}}}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunResult {
    /// Final outcome per case name.
    pub cases: BTreeMap<String, CaseResult>,
}

/// The project's final word on one case; rounds and baselines are its own business.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseResult {
    /// Passed or failed.
    pub status: Status,
    /// Human-readable observation, e.g. "p95 = 240ms".
    #[serde(default)]
    pub detail: String,
    /// Benchmark target text, which must equal the step's, e.g. "p95 ≤ 300ms".
    #[serde(default)]
    pub target: Option<String>,
}

/// Outcome the project (or, for a 实测 case, the K) reports for one case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// The case held.
    Passed,
    /// The case did not hold.
    Failed,
}

/// The K's verdict on one 实测 case from `result --case NAME=passed|failed[:reason]`,
/// e.g. `failed:刷新后状态丢失`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reported {
    /// Passed or failed.
    pub status: Status,
    /// The K's reason or note, e.g. "刷新后状态丢失".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// [`Case::fingerprint`] of the case the verdict judged, stamped by gsdv when it resolves
    /// the name against the committed step; empty as the K sends it (and in older stores).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fingerprint: String,
}

impl Reported {
    /// Whether two verdict sets say the same per case (status and detail; the fingerprint is
    /// gsdv's, not the K's). Example: {a: passed} vs {a: passed "ok"} -> false.
    pub fn same(left: &BTreeMap<String, Self>, right: &BTreeMap<String, Self>) -> bool {
        left.len() == right.len()
            && left.iter().zip(right).all(|((name, a), (other, b))| {
                name == other && a.status == b.status && a.detail == b.detail
            })
    }

    /// Key the K's `--case` verdicts by case full name: a bare case ID belongs to `step`.
    /// Example: ("marjie", [("r4p2", passed), ("marjie/x1y2", failed)]) ->
    /// {"marjie/r4p2": passed, "marjie/x1y2": failed}; the same case twice -> Err.
    pub fn by_full_name(
        step: &str,
        raw: Vec<(String, Self)>,
    ) -> Result<BTreeMap<String, Self>, String> {
        let mut named = BTreeMap::new();
        for (name, verdict) in raw {
            let full = if name.contains('/') {
                name
            } else {
                format!("{step}/{name}")
            };
            if named.contains_key(&full) {
                return Err(format!("--case {full} is reported twice"));
            }
            named.insert(full, verdict);
        }
        Ok(named)
    }

    /// Parse one `--case` value into (name as written, verdict).
    /// Example: "r4p2=failed:刷新后状态丢失" -> ("r4p2", Failed "刷新后状态丢失"); "r4p2=ok" -> Err.
    pub fn parse(value: &str) -> Result<(String, Self), String> {
        let (name, verdict) = value
            .split_once('=')
            .filter(|(name, _)| !name.trim().is_empty())
            .ok_or_else(|| format!("--case {value:?}: expected NAME=passed|failed[:reason]"))?;
        let (status, detail) = verdict.split_once(':').unwrap_or((verdict, ""));
        let status = match status.trim() {
            "passed" => Status::Passed,
            "failed" => Status::Failed,
            other => {
                return Err(format!(
                    "--case {value:?}: verdict {other:?} is not passed or failed"
                ));
            }
        };
        Ok((
            name.trim().to_owned(),
            Self {
                status,
                detail: detail.trim().to_owned(),
                fingerprint: String::new(),
            },
        ))
    }
}

/// Check the K's verdicts (by full name, [`Reported::by_full_name`]) against the step's 实测
/// cases and stamp each with the fingerprint of the case it judges. Unknown or Suite-judged
/// cases are refused.
/// Example: step marjie with 实测 r4p2, {"marjie/r4p2": passed} -> {"marjie/r4p2": passed
/// (fingerprint of r4p2)}; {"marjie/k3f9": passed} for a Suite case -> Err("… is not a 实测 case …").
pub fn resolve_reported(
    cases: &[Case],
    step: &str,
    reported: BTreeMap<String, Reported>,
) -> Result<BTreeMap<String, Reported>, String> {
    let expected = || {
        let names = cases
            .iter()
            .filter(|case| case.reported)
            .map(|case| case.name.as_str())
            .collect::<Vec<_>>();
        if names.is_empty() {
            "the step has no 实测 cases".to_owned()
        } else {
            format!("the step's 实测 cases: {}", names.join(", "))
        }
    };
    let mut resolved = reported;
    for (name, verdict) in &mut resolved {
        let case = cases
            .iter()
            .find(|case| &case.name == name)
            .ok_or_else(|| {
                format!(
                    "--case {name}: step {step} has no such case; {}",
                    expected()
                )
            })?;
        if !case.reported {
            return Err(format!(
                "--case {name} is not a 实测 case (its title does not start with `实测` and a space), so its Suite judges it; {}",
                expected()
            ));
        }
        verdict.fingerprint = case.fingerprint.clone();
    }
    Ok(resolved)
}

/// The cases a Suite judges, in order: every case but the 实测 ones.
/// Example: [a/k1, a/op01 (实测)] -> [a/k1].
pub fn suite_cases(cases: &[Case]) -> Vec<Case> {
    cases
        .iter()
        .filter(|case| !case.reported)
        .cloned()
        .collect()
}

/// A case, suite gate, or infrastructure verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Every case passed and every benchmark reported the step's target.
    Passed,
    /// A case or target failed, or the Suite broke the contract.
    Failed,
    /// No Suite in the Catalog declares the case, or the K reported no verdict for a 实测 case.
    Missing,
    /// The environment did not let the run produce a result.
    Invalid,
}

/// The gate's per-case details and metadata.
#[derive(Debug, Serialize)]
pub struct Report {
    /// Aggregate gate status.
    pub verdict: Verdict,
    /// Case verdicts and diagnostics, keyed by case name.
    pub cases: BTreeMap<String, CaseReport>,
    /// Environment or coverage detail when it applies to the entire run.
    pub detail: String,
}

/// gsdv's judgment of one case.
#[derive(Debug, Serialize)]
pub struct CaseReport {
    /// Case verdict.
    pub verdict: Verdict,
    /// The failure or missing reason, or the project's detail.
    pub detail: String,
}

impl Catalog {
    /// Check names and leases, e.g. a duplicated Suite name or `exclusive: ["a/b"]` -> violation.
    fn validate(&self) -> Result<(), Violation> {
        let mut names = BTreeSet::new();
        for suite in &self.suites {
            if !safe_segment(&suite.name) {
                return violation(format!(
                    "Suite name {:?} is not a safe identifier",
                    suite.name
                ));
            }
            if !names.insert(suite.name.as_str()) {
                return violation(format!("Suite {} is declared twice", suite.name));
            }
            let mut resources = BTreeSet::new();
            for resource in &suite.exclusive {
                if !safe_segment(resource) || !resources.insert(resource.as_str()) {
                    return violation(format!(
                        "Suite {} has an invalid or repeated exclusive resource {resource:?}",
                        suite.name
                    ));
                }
            }
        }
        Ok(())
    }

    /// The Suites that run a step's cases, in Catalog order; each case belongs to at most one.
    /// Example: cases [a/k1, a/k2] with keyboard -> [a/k1] and perf -> [a/k2] -> [keyboard, perf].
    pub fn select(&self, cases: &[Case]) -> Result<Vec<&Suite>, Violation> {
        self.validate()?;
        let mut selected = BTreeSet::new();
        for case in cases {
            let mut owners = self
                .suites
                .iter()
                .enumerate()
                .filter(|(_, suite)| suite.cases.contains(&case.name));
            if let Some((index, first)) = owners.next() {
                if let Some((_, second)) = owners.next() {
                    return violation(format!(
                        "case {} is declared by both {} and {}",
                        case.name, first.name, second.name
                    ));
                }
                selected.insert(index);
            }
        }
        Ok(selected
            .into_iter()
            .map(|index| &self.suites[index])
            .collect())
    }
}

/// Judge every step case: a 实测 case by the K's verdict in `reported` (keyed by full name),
/// any other case against the results of the Suites that declare it.
/// Example: a case no Suite declares -> Missing; a benchmark with another target -> Failed;
/// a 实测 case reported `failed:x` -> Failed "x"; an unreported 实测 case, or one edited after
/// its verdict -> Missing.
pub fn judge(
    cases: &[Case],
    runs: &[(&Suite, RunResult)],
    reported: &BTreeMap<String, Reported>,
) -> Report {
    let mut report = Report {
        verdict: Verdict::Passed,
        cases: BTreeMap::new(),
        detail: String::new(),
    };
    if cases.is_empty() {
        report.verdict = Verdict::Missing;
        report.detail = "step has no committed verification cases".into();
        return report;
    }
    for case in cases {
        let assessment = if case.reported {
            assess_reported(case, reported.get(&case.name))
        } else {
            match runs
                .iter()
                .find(|(suite, _)| suite.cases.contains(&case.name))
            {
                Some((suite, result)) => assess(case, suite, result),
                None => CaseReport {
                    verdict: Verdict::Missing,
                    detail: "no Suite in the Catalog declares this case".into(),
                },
            }
        };
        // Failed outranks Missing, which outranks Passed.
        if report.verdict == Verdict::Passed || assessment.verdict == Verdict::Failed {
            report.verdict = assessment.verdict;
        }
        report.cases.insert(case.name.clone(), assessment);
    }
    report
}

/// Judge a 实测 case by the K's verdict, e.g. Some(failed "x") -> Failed "x"; None -> Missing;
/// a verdict on an older text of the case (fingerprint differs) -> Missing. A verdict without a
/// fingerprint (older stores) counts for the current text.
fn assess_reported(case: &Case, verdict: Option<&Reported>) -> CaseReport {
    match verdict {
        Some(verdict)
            if !verdict.fingerprint.is_empty() && verdict.fingerprint != case.fingerprint =>
        {
            CaseReport {
                verdict: Verdict::Missing,
                detail: "the case changed after the K verified it; it needs a new verdict".into(),
            }
        }
        Some(verdict) => CaseReport {
            verdict: match verdict.status {
                Status::Passed => Verdict::Passed,
                Status::Failed => Verdict::Failed,
            },
            detail: verdict.detail.clone(),
        },
        None => CaseReport {
            verdict: Verdict::Missing,
            detail: "the K did not report a verdict for this 实测 case".into(),
        },
    }
}

/// Judge one declared case, e.g. a passed benchmark reporting "p95 ≤ 500ms" for "p95 ≤ 300ms" -> Failed.
fn assess(case: &Case, suite: &Suite, result: &RunResult) -> CaseReport {
    let failed = |detail: String| CaseReport {
        verdict: Verdict::Failed,
        detail,
    };
    let Some(outcome) = result.cases.get(&case.name) else {
        return failed(format!("{} did not report this case", suite.name));
    };
    if let Some(target) = &case.target
        && outcome.target.as_deref().map(str::trim) != Some(target.trim())
    {
        return failed(format!(
            "target mismatch: the step requires {target:?}, {} reported {:?}",
            suite.name,
            outcome.target.as_deref().unwrap_or_default()
        ));
    }
    CaseReport {
        verdict: match outcome.status {
            Status::Passed => Verdict::Passed,
            Status::Failed => Verdict::Failed,
        },
        detail: outcome.detail.clone(),
    }
}

/// A protocol identifier usable as a child path, e.g. `keyboard` -> true, `..` -> false.
pub fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// Parse a JSON document gsdv trusts, e.g. a cached Catalog or a lease reply.
pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8], label: &str) -> Result<T> {
    serde_json::from_slice(bytes).with_context(|| format!("invalid {label} JSON"))
}

/// Parse a document an entry printed; a broken one is a contract violation.
/// Example: `nmk-run` stdout with a log line before the JSON -> Violation.
pub fn decode_project<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    label: &str,
) -> Result<T, Violation> {
    serde_json::from_slice(bytes)
        .map_err(|error| Violation(format!("invalid {label} JSON: {error}")))
}
