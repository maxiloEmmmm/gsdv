//! The ledger record of a Suite gate or landing run in flight: written before the run starts,
//! so a restart resumes it and a late or repeated result is recognized.
use serde::{Deserialize, Serialize};

/// Why a Suite runs; written to the evidence manifest as "probe", "gate" or "land".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuitePurpose {
    /// A K's self-check of its branch head; not in the ledger.
    Probe,
    /// The check of a K's `result` on the trunk plus its branch.
    Gate,
    /// The re-check of an accepted change on the current trunk before it lands.
    Land,
}

impl SuitePurpose {
    /// Manifest value, e.g. Gate -> "gate".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Probe => "probe",
            Self::Gate => "gate",
            Self::Land => "land",
        }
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
    /// Gate or Land.
    pub purpose: SuitePurpose,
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
    /// Queued or running.
    pub state: NmkSuiteState,
    /// Attempt identity; a finished run whose attempt no longer matches is dropped.
    #[serde(default)]
    pub attempt: u64,
}
