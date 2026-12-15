//! The ledger record of a Suite gate or landing run in flight: written before the run starts,
//! so a restart resumes it and a late or repeated result is recognized.
use crate::nmk_contract::Reported;
use crate::nmk_runs::Purpose;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Journal and digest name of a purpose, e.g. Gate -> "gate".
pub fn purpose_name(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Gate => "gate",
        Purpose::Probe => "probe",
        Purpose::Land => "land",
    }
}

/// Where a recorded run stands. A held run keeps `Queued` and carries a Suite block item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkSuiteState {
    /// Waiting to be started (again), e.g. after a restart.
    Queued,
    /// A background task runs it in this process.
    Running,
}

/// One gate or landing run of a change, e.g. gate of k3's c84 plan 0 at 9f1e2a.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkSuiteRun {
    /// Gate or Land (a probe is never recorded).
    pub purpose: Purpose,
    /// Delivering K, e.g. "k3".
    pub worker: String,
    /// Plan the delivery answers, e.g. 0.
    pub plan: u64,
    /// Delivered branch head, e.g. "9f1e2a".
    pub head: String,
    /// Gate: the K's branch, e.g. "nmk/c84"; Land: empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    /// Gate: the `result` text recorded once the gate passes; Land: empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Gate: the branch changes nothing against the trunk.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub empty: bool,
    /// Gate: the K's verdicts on the step's 实测 cases by full name from `result --case`, e.g.
    /// {"marjie/r4p2": passed}. Land: empty; the run reads them from the deliveries it lands.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reported: BTreeMap<String, Reported>,
    /// Queued or running.
    pub state: NmkSuiteState,
    /// Attempt identity; a finished run whose attempt no longer matches is dropped.
    #[serde(default)]
    pub attempt: u64,
}
