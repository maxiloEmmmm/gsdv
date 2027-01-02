//! NMK v2 control-plane ledger: NS, agents, bindings, changes, K declarations, questions and
//! mail of one workspace, kept in `ledger.json` under the workspace's NMK dir. Every method is
//! pure (time comes in as `at`, Unix milliseconds); the runtime owns the one `Ledger` and saves
//! it through [`store::save`]. Each field is written only by the module named on it.
mod active;
mod agent;
mod amend;
mod binding;
mod cancel;
mod carried;
mod change;
mod conversation;
mod declaration;
mod dispatch;
mod doc_seen;
mod done;
mod error;
mod file;
mod fit;
mod joint;
mod mail;
mod name;
mod ns;
mod question;
mod queue;
mod removed_ns;
mod round;
mod routing;
mod share;
pub mod store;
mod unlisted;
mod wait;
mod which_m;
mod worktree;

pub use active::{Halted, Idle};
pub use agent::{Agent, AgentRole, K_RULES};
pub use binding::Binding;
pub use cancel::Cancelled;
pub use carried::{
    Delivery, EnvironmentPause, Integrated, Integration, Lane, LaneKey, MergeStatus, Review,
    ReviewStatus, SpecReference, SpecSnapshot,
};
pub use change::Change;
pub use conversation::{Conversation, Recorded};
pub use declaration::is_k_label;
pub use dispatch::{Dispatch, Dispatched, Reach};
use doc_seen::document_of;
pub use doc_seen::{DocDiff, DocRead, DocSeen, DocsRead, at_or_below, doc_parent};
pub use done::Finished;
pub use error::LedgerError;
pub use file::{DoneWritten, LedgerFile, LedgerWrite};
pub use fit::{ANY, Asked, Said, Want, Written, condition, flags, is_at, places_for, words};
pub use joint::{JointMoved, JointWait, short_step};
pub use mail::{MInbox, Mail, MailKind, Wake};
pub use ns::{FIRST_NS, NewNs, Ns, main_agent_id};
pub use question::{Answerer, Asker, QKind, QState, Question, QuestionDraft};
pub use queue::{
    Borrow, Gate, Job, JobState, JobTests, Normal, Occupied, Placed, Stop, Told, Turn, Work,
    claims_of, ids_of, machines_of, next, place_of, shown, tests_of,
};
pub use removed_ns::RemovedNs;
pub use routing::{DocRoute, GIT_EDITOR};
pub use share::Shares;
pub use which_m::{Given, Pick, RouteChange, WhichM};
pub use worktree::Worktree;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

/// The whole NMK control plane of one workspace, e.g. an empty ledger holds only NS "main"
/// with its Main conversation agent "c-main".
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    /// NS by ID, e.g. "main" -> Main. Written by `ns.rs` (names by `name.rs`).
    pub ns: BTreeMap<String, Ns>,
    /// NS the user removed, with everything that lived in them. Written by `removed_ns.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub removed_ns: BTreeMap<String, RemovedNs>,
    /// Main conversations, N and M by ID, e.g. "c-main", "n1", "m2". Written by `agent.rs`
    /// (a Main conversation also by `ns.rs`, with its NS; names by `name.rs`, their sessions by
    /// `conversation.rs`).
    pub agents: BTreeMap<String, Agent>,
    /// N–M bindings, e.g. {n1 -> m1}: an unassigned node an N edits defaults to its one M.
    /// Written by `binding.rs`.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub bindings: BTreeSet<Binding>,
    /// The M a spec node (and the nodes under it) belongs to, e.g. "shop#p1/t1" -> "m1": its
    /// document changes go to that M. Written by `binding.rs` (`assign`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub doc_owner: BTreeMap<String, String>,
    /// What the user said about working on a spec node (and the nodes under it), e.g. "shop#p1/t1"
    /// -> true (begin), "shop#p1/t1/a1" -> false (not this one); nothing said is inactive. Written
    /// by `active.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub doc_active: BTreeMap<String, bool>,
    /// Which agent sent a spec node's work out last, e.g. "shop#p1/t1" -> {all: n9}: the questions
    /// about it go back to that agent. Written by `dispatch.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub dispatched: BTreeMap<String, Dispatched>,
    /// Which step tries a feature's parts together, and the steps it waits for, e.g. "web#p1/t1/a1" ->
    /// ["api#p1/t1/b2"]. Written by `joint.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub joint: BTreeMap<String, Vec<String>>,
    /// What the user took off the lists of an NS, by NS: documents, with everything under them, and N
    /// without one, e.g. {"main": ["n4", "shop#p1/t1"]}. Written by `unlisted.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub unlisted: BTreeMap<String, BTreeSet<String>>,
    /// Changes by ID, e.g. "c34". Created by `change.rs` (`open_change`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub changes: BTreeMap<String, Change>,
    /// M -> K label -> changes the M declared that K works on, e.g. m1 -> k13 -> {c34, c40}.
    /// Written by `declaration.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub declarations: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// The worktree of each change, keyed by change ID, e.g. c34 -> <nmk dir>/worktrees/c34.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub worktrees: BTreeMap<String, Worktree>,
    /// Questions for the user by ID, e.g. "d155"; closed ones stay as history. Written by
    /// `question.rs` (`which_m.rs` asks and closes through it).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub questions: BTreeMap<String, Question>,
    /// Mail to M and to the K of a change, oldest first. Written by `mail.rs`.
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub mail: VecDeque<Mail>,
    /// Merge lanes: head last seen and trial worktree per (repository, target branch).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<Lane>,
    /// Accepted changes waiting to land, in acceptance order, e.g. [c34, c40].
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub land_queue: VecDeque<String>,
    /// What waits for a test machine or has one, in the order of the queue, e.g. [t12, t13]. Written by
    /// `queue.rs`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub queue: Vec<Job>,
    /// What each test needs, as its K said when it handed it in last, by repository, e.g. {"svc": {"tasks":
    /// one x86 machine for 20 minutes}}. Written by `fit.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub said: BTreeMap<PathBuf, BTreeMap<String, Said>>,
    /// The main dialogue stopped the queue: nobody gets a machine until it goes on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub queue_stopped: bool,
    /// When each M got a test machine last, Unix ms, e.g. {"m1": 1798732800000}. Written by `share.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub served: BTreeMap<String, u64>,
    /// Target branches gsdv owns per repository and step.
    #[serde(skip_serializing_if = "crate::nmk_target::TargetBranches::is_empty")]
    pub branches: crate::nmk_target::TargetBranches,
    /// The document change feed, oldest first.
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub doc_changes: VecDeque<crate::nmk_doc_change::NmkDocChange>,
    /// Each spec node as last seen on its spec branch, by graph ID, so a load finds what
    /// changed (the work trigger). Written by `doc_seen.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub doc_seen: BTreeMap<String, DocSeen>,
    /// Repositories whose spec branch was seen, also one without a spec, with that branch,
    /// e.g. {"svc/shop": "main"}: only the first sight is a baseline. Written by `doc_seen.rs`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub doc_repos: BTreeMap<PathBuf, String>,
    /// A workspace pause waiting for the user's confirmation, e.g. a full disk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_pause: Option<EnvironmentPause>,
    /// Last serial handed out per ID domain, so a removed record never gives its ID away.
    pub serials: Serials,
}

/// Last serial handed out per ID domain, e.g. {change: 34, question: 155} -> next c35, d156.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Serials {
    /// Changes, e.g. 34 after c34.
    pub change: u64,
    /// Questions, e.g. 155 after d155.
    pub question: u64,
    /// Mail sequence numbers, e.g. 7 after mail 7.
    pub mail: u64,
    /// N agents, e.g. 3 after n3.
    pub n: u64,
    /// M agents, e.g. 2 after m2.
    pub m: u64,
    /// Jobs for the test machines, e.g. 12 after t12.
    pub job: u64,
}

impl Default for Ledger {
    /// An empty ledger with the default NS and its Main conversation, e.g. -> {main: Main},
    /// agents {c-main}.
    fn default() -> Self {
        let mut ledger = Self {
            ns: BTreeMap::new(),
            removed_ns: BTreeMap::new(),
            agents: BTreeMap::new(),
            bindings: BTreeSet::new(),
            doc_owner: BTreeMap::new(),
            doc_active: BTreeMap::new(),
            dispatched: BTreeMap::new(),
            unlisted: BTreeMap::new(),
            joint: BTreeMap::new(),
            changes: BTreeMap::new(),
            declarations: BTreeMap::new(),
            worktrees: BTreeMap::new(),
            questions: BTreeMap::new(),
            mail: VecDeque::new(),
            lanes: Vec::new(),
            land_queue: VecDeque::new(),
            queue: Vec::new(),
            said: BTreeMap::new(),
            queue_stopped: false,
            served: BTreeMap::new(),
            branches: Default::default(),
            doc_changes: VecDeque::new(),
            doc_seen: BTreeMap::new(),
            doc_repos: BTreeMap::new(),
            environment_pause: None,
            serials: Serials::default(),
        };
        ledger.ensure_ns();
        ledger
    }
}

/// Numeric part of a serial ID for ordering, e.g. "d155" -> 155, "c-main" -> 0.
fn serial_of(id: &str) -> u64 {
    id.trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(0)
}

/// Reject blank text, e.g. "  " -> Err(EmptyText), "fix it" -> Ok.
fn require_text(text: &str) -> Result<(), LedgerError> {
    if text.trim().is_empty() {
        Err(LedgerError::EmptyText)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod agent_test;
#[cfg(test)]
mod binding_test;
#[cfg(test)]
mod declaration_test;
#[cfg(test)]
mod dispatch_test;
#[cfg(test)]
mod mail_test;
#[cfg(test)]
mod ns_test;
#[cfg(test)]
mod question_test;
#[cfg(test)]
mod store_test;
#[cfg(test)]
mod unlisted_test;
