//! Changes: one development of an M on a step, with its own branch and worktree; opened by its
//! M with `start`.
use super::{AgentRole, Delivery, LaneKey, Ledger, LedgerError, MergeStatus, Review};
use super::{SpecSnapshot, require_text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// One change, keyed by its ID in [`Ledger::changes`], e.g. "c34" -> m1's development of
/// step "shop#p1/t1/a1b2c3" on branch "nmk/main/c34".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    /// NS of its M, e.g. "main".
    pub ns: String,
    /// The M that owns it, e.g. "m1"; never changes.
    pub m: String,
    /// The step it develops, e.g. "shop#p1/t1/a1b2c3".
    pub node: String,
    /// What it is about when it was opened: the step's title, e.g. "导出按钮".
    pub text: String,
    /// Unix milliseconds when it was opened.
    pub at: u64,
    /// Its branch, "nmk/<ns>/<id>", e.g. "nmk/main/c34".
    pub branch: String,
    /// Later changes of its cases by the user's words (`amend`), oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amendments: Vec<String>,
    /// The spec each plan works from, by plan, e.g. {0: spec 3f2a}.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plan_specs: BTreeMap<u64, SpecSnapshot>,
    /// Delivery rounds and their verdicts, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviews: Vec<Review>,
    /// Latest result per K label, e.g. k13 -> "done: …"; read by queries, never pushed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub results: BTreeMap<String, String>,
    /// Delivered branch head per K label, e.g. k13 -> nmk/main/c34 at 3f2a.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deliveries: BTreeMap<String, Delivery>,
    /// Integration state per K label, e.g. k13 -> integrated.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub merges: BTreeMap<String, MergeStatus>,
    /// The `--cmd` run in flight (gate or landing), written before it starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<crate::nmk_verify::NmkVerifyRun>,
    /// Summaries of consecutive failed `--cmd` runs, cleared when it lands.
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    pub verify_failures: VecDeque<String>,
    /// Held actions of this change with their reasons, e.g. its landing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<crate::nmk_block::NmkBlock>,
    /// Lane its branch was cut from, set with its worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<LaneKey>,
    /// Set when it was cancelled; it is closed from then on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<crate::nmk_cancel::NmkCancel>,
    /// When it entered the state the progress view shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_since: Option<crate::nmk_progress::NmkStateSince>,
    /// Unix milliseconds when it landed; it is closed from then on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed_at: Option<u64>,
    /// Landed, but its step's check-off commit is still owed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tick_pending: bool,
}

impl Change {
    /// Whether work on it can still happen, e.g. landed or cancelled -> false.
    pub fn is_open(&self) -> bool {
        self.landed_at.is_none() && self.cancelled.is_none()
    }
}

impl Ledger {
    /// Open a change for an M and return its ID. Example: ("m1", "shop#p1/t1/a1b2c3",
    /// "导出按钮", at) -> "c1" on branch "nmk/main/c1".
    pub fn open_change(
        &mut self,
        m: &str,
        node: &str,
        text: &str,
        at: u64,
    ) -> Result<String, LedgerError> {
        require_text(node)?;
        require_text(text)?;
        let ns = self.agent_as(m, AgentRole::M)?.ns.clone();
        self.serials.change += 1;
        let id = format!("c{}", self.serials.change);
        let change = Change {
            branch: format!("nmk/{ns}/{id}"),
            ns,
            m: m.to_owned(),
            node: node.to_owned(),
            text: text.to_owned(),
            at,
            amendments: Vec::new(),
            plan_specs: BTreeMap::new(),
            reviews: Vec::new(),
            results: BTreeMap::new(),
            deliveries: BTreeMap::new(),
            merges: BTreeMap::new(),
            verify: None,
            verify_failures: VecDeque::new(),
            blocks: Vec::new(),
            base: None,
            cancelled: None,
            state_since: None,
            landed_at: None,
            tick_pending: false,
        };
        self.changes.insert(id.clone(), change);
        Ok(id)
    }
}
