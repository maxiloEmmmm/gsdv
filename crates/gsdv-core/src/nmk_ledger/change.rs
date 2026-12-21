//! Changes: one unit of work of an M on a spec node, with its own branch and worktree.
//! Opened by its M (development) or by an N's / Main's smoke or research request.
use super::{AgentRole, Delivery, LaneKey, Ledger, LedgerError, MailKind, MergeStatus, Review};
use super::{SpecSnapshot, require_text};
use crate::nmk_model::NmkTaskKind;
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
    /// Who opened it: the M itself, or the N / Main that requested a smoke or research,
    /// e.g. "n1".
    pub source: String,
    /// The spec node it works on, e.g. "shop#p1/t1/a1b2c3".
    pub node: String,
    /// Development, smoke or research.
    pub kind: NmkTaskKind,
    /// What it is about, as written when it was opened.
    pub text: String,
    /// Unix milliseconds when it was opened.
    pub at: u64,
    /// Its branch, "nmk/<ns>/<id>", e.g. "nmk/main/c34".
    pub branch: String,
    /// Later additions to the request, oldest first.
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
    #[serde(
        default,
        deserialize_with = "crate::nmk_block::known_blocks",
        skip_serializing_if = "Vec::is_empty"
    )]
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
    /// Development, "m1", "导出按钮", at) -> "c1" on branch "nmk/main/c1".
    pub fn open_change(
        &mut self,
        m: &str,
        node: &str,
        kind: NmkTaskKind,
        source: &str,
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
            source: source.to_owned(),
            node: node.to_owned(),
            kind,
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

    /// An N's or Main's smoke / research request: open a change for the M named (an N must be
    /// bound to it, a Main shares its NS) or else the node's M ([`Ledger::route`]), and mail
    /// it on the change. Example: ("n1", node, Smoke, "跑一遍导出", None, at) with n1 -> m1
    /// -> "c2", mail to m1; Development -> Err(NotRequestKind).
    pub fn request(
        &mut self,
        by: &str,
        node: &str,
        kind: NmkTaskKind,
        text: &str,
        m: Option<&str>,
        at: u64,
    ) -> Result<String, LedgerError> {
        if kind == NmkTaskKind::Development {
            return Err(LedgerError::NotRequestKind);
        }
        require_text(text)?;
        let by_agent = self
            .agents
            .get(by)
            .ok_or_else(|| LedgerError::UnknownAgent(by.to_owned()))?;
        let m = match (by_agent.role, m) {
            (AgentRole::M, _) => {
                return Err(LedgerError::WrongRole {
                    id: by.to_owned(),
                    want: AgentRole::N,
                });
            }
            (AgentRole::N, Some(m)) => {
                self.check_pair(by, m)?;
                if !self.bound_ms(by).contains(&m) {
                    return Err(LedgerError::NotBound {
                        n: by.to_owned(),
                        m: m.to_owned(),
                    });
                }
                m.to_owned()
            }
            (AgentRole::Main, Some(m)) => {
                if self.agent_as(m, AgentRole::M)?.ns != by_agent.ns {
                    return Err(LedgerError::CrossNs {
                        n: by.to_owned(),
                        m: m.to_owned(),
                    });
                }
                m.to_owned()
            }
            (_, None) => self.route(node, by)?.to_owned(),
        };
        let change = self.open_change(&m, node, kind, by, text, at)?;
        let mail = format!("{by} requests {kind} of {node} as {change}: {text}");
        self.append_mail(&m, Some(&change), MailKind::Request, &mail, at)?;
        Ok(change)
    }
}
