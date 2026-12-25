//! Where a change is, in the words every view and query uses ([`ChangeState::text`]), and when it
//! got there ([`NmkStateSince`], stored on the change).
use crate::data::AppLanguage;
use serde::{Deserialize, Serialize};

/// Where one change is, e.g. `Waiting("c13、d7")`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "detail")]
pub enum ChangeState {
    /// Opened, no K declared on it yet.
    Queued,
    /// A K works on it.
    Developing,
    /// Its `--cmd` cases run, or its delivery is being put together.
    Verifying,
    /// A delivery gsdv did not accept by itself waits for its verdict.
    Accepting,
    /// Accepted, landing on its target branch.
    Landing,
    /// Waiting for changes to land or questions to be answered, e.g. "c13、d7".
    Waiting(String),
    /// Held by gsdv until its M continues it, with the reason's first line.
    Held(String),
    /// Its last `--cmd` run failed and its K is on it again: the failed case, e.g. "r4p2".
    Failed(String),
    /// Stopped where it was: its document is inactive.
    Inactive,
    /// Landed on its target branch.
    Landed,
    /// Cancelled.
    Cancelled,
}

/// When a change entered the state the views show, e.g. {state: "waiting", at: …}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkStateSince {
    /// The state's key ([`ChangeState::key`]), e.g. "waiting".
    pub state: String,
    /// Unix milliseconds when the change entered it.
    pub at: u64,
}

impl ChangeState {
    /// The state in the user's words. Example: (Chinese, Waiting("c13")) -> "等 c13";
    /// (Chinese, Failed("a/r4p2")) -> "失败：a/r4p2".
    pub fn text(&self, language: AppLanguage) -> String {
        let plain = |source: &'static str| crate::i18n::text(language, source).to_owned();
        let with = |source: &'static str, detail: &str| {
            crate::i18n::text_with_arg(language, source, "{detail}", detail.to_owned())
        };
        match self {
            Self::Queued => plain("Waiting for a K"),
            Self::Developing => plain("Developing"),
            Self::Verifying => plain("Verifying"),
            Self::Accepting => plain("Being accepted"),
            Self::Landing => plain("Landing"),
            Self::Waiting(what) => with("Waiting for {detail}", what),
            Self::Held(reason) => with("Held: {detail}", reason),
            Self::Failed(cases) => with("Failed: {detail}", cases),
            Self::Inactive => plain("Inactive"),
            Self::Landed => plain("Landed"),
            Self::Cancelled => plain("Cancelled"),
        }
    }

    /// The state without its detail, as [`NmkStateSince`] stores it (the serde tag).
    /// Example: Waiting("c13") -> "waiting"; Failed("a/r4p2") -> "failed".
    pub fn key(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Developing => "developing",
            Self::Verifying => "verifying",
            Self::Accepting => "accepting",
            Self::Landing => "landing",
            Self::Waiting(_) => "waiting",
            Self::Held(_) => "held",
            Self::Failed(_) => "failed",
            Self::Inactive => "inactive",
            Self::Landed => "landed",
            Self::Cancelled => "cancelled",
        }
    }
}
