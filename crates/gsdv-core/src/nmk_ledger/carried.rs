//! Records v2 keeps from v1's verification and merge line, each defined once here: spec
//! snapshots, deliveries, merge lanes and their trial worktrees, review rounds and the
//! workspace pause.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Where a plan's spec is: the commit of the step's repository's spec branch gsdv had loaded
/// when the plan was handed out, and the step's document in it.
/// Example: {commit: "3f2a…", repo: "svc/a", document: "gsdv-spec/ps/a1b2.p/c3d4.t.md"}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecSnapshot {
    /// Spec branch commit, e.g. "3f2a9c…".
    pub commit: String,
    /// Unix milliseconds when it was taken: a document change mailed later is not in it.
    #[serde(default)]
    pub at: u64,
    /// The step's repository relative to the workspace ("" for the workspace's own), e.g. "svc/a".
    #[serde(default)]
    pub repo: PathBuf,
    /// The document holding the step, relative to its repository, as git sees it in `commit`,
    /// e.g. "gsdv-spec/ps/a1b2.p/c3d4.t.md".
    pub document: PathBuf,
    /// The coordination nodes whose References reach the step, walked up level by level, each
    /// at the commit its repository's spec checkout was loaded from at the same time, e.g.
    /// [orbit-api#cmyr/bftc at 4034262] for a step of orbit-common.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<SpecReference>,
}

/// One coordination node of a plan's spec snapshot: where its document is read.
/// Example: {node: "orbit-api#cmyr/bftc", commit: "4034262…", repo: "core/orbit-api",
/// document: "gsdv-spec/ps/cmyr.api/bftc.task-due.md"}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecReference {
    /// The node's ID in the reference graph, e.g. "orbit-api#cmyr/bftc".
    pub node: String,
    /// Spec branch commit of its repository, e.g. "4034262…".
    pub commit: String,
    /// Its repository relative to the workspace ("" for the workspace's own), e.g. "core/orbit-api".
    #[serde(default)]
    pub repo: PathBuf,
    /// The document holding the node, relative to its repository, as git sees it in `commit`.
    pub document: PathBuf,
}

/// The one delivery of a change: what its K's last `result` handed over, whoever the K is now,
/// e.g. c4 plan 1 at 3f2a, in the trial worktree. A newer `result`, a return, an amendment or a
/// cancel takes it out of play ([`super::Change::current`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    /// Plan the delivery answered, e.g. 1.
    pub plan: u64,
    /// Branch head at `result`, e.g. "3f2a…"; the change is `merge-base(trunk, head)..head`.
    pub head: String,
    /// The K's words, e.g. "done: …"; read by queries, never pushed.
    pub text: String,
    /// How each case of the step was verified. A landing runs its `--cmd` cases again only when its candidate differs from the tree they passed
    /// on in paths they may read.
    #[serde(default)]
    pub verified: crate::nmk_verify::NmkVerified,
    /// Where it stands, e.g. Integrated.
    pub merge: MergeStatus,
}

/// Where a delivered branch stands: trial worktree, then trunk, e.g. `Integrated`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeStatus {
    /// Checked and waiting for the next trial-worktree rebuild.
    Queued,
    /// In the trial worktree awaiting a verdict; lists the touched paths.
    Integrated {
        /// Paths the branch changes against the trunk, e.g. `["src/a.rs"]`.
        files: Vec<String>,
    },
    /// Squashed into the trunk; lists the touched paths.
    Landed {
        /// Paths the squash commit changes, e.g. `["src/a.rs"]`.
        files: Vec<String>,
    },
    /// The branch changes nothing against the trunk, e.g. the behaviour was there.
    Empty,
    /// Out of play: the branch no longer merges into the trunk; its K resolves and delivers again.
    Conflict {
        /// What conflicts, e.g. `src/a.rs`.
        detail: String,
    },
    /// The branch merges into the trunk but not next to other deliveries awaiting a verdict;
    /// it enters the trial worktree once those are accepted or returned.
    Waiting {
        /// Changes it waits for, e.g. `["c71"]`.
        behind: Vec<String>,
    },
    /// Out of play: a newer `result` took its place, or it was returned, amended or cancelled.
    Withdrawn,
}

/// One merge lane: a target branch of one repository. Same lane runs one job at a time (one
/// ref, one CAS); different lanes run in parallel. Example: (svc/shop-task, release/3.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LaneKey {
    /// Repository relative to the workspace ("" = the workspace's own repo), e.g. "svc/a".
    #[serde(default)]
    pub repo: PathBuf,
    /// Target branch, e.g. "release/3.2".
    pub branch: String,
}

impl LaneKey {
    /// Build a key. Example: ("svc/a", "main") -> svc/a @ main.
    pub fn new(repo: impl Into<PathBuf>, branch: impl Into<String>) -> Self {
        Self {
            repo: repo.into(),
            branch: branch.into(),
        }
    }
}

impl std::fmt::Display for LaneKey {
    /// Short label for replies and journal rows, e.g. `svc/a · release/3.2`; the workspace's own
    /// repo shows as `.`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let repo = if self.repo.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            self.repo.display().to_string()
        };
        write!(f, "{repo} · {}", self.branch)
    }
}

/// Ledger record of one lane: the branch head gsdv last saw and the lane's trial worktree.
/// Example: {key: (svc/a, main), head: "1b42…", trial: None}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lane {
    /// Repository and target branch.
    pub key: LaneKey,
    /// Head gsdv last saw or advanced the branch to, e.g. "1b42a4e…".
    #[serde(default)]
    pub head: String,
    /// The lane's trial worktree, while deliveries await a verdict (removed when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial: Option<Integration>,
}

/// A lane's trial worktree: the trunk head plus every branch awaiting a verdict, merged in
/// order, e.g. main + nmk/main/c4 + nmk/main/c6.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Integration {
    /// Root of the trial worktree, e.g. ~/.gsdv/nmk/<ws>/integration.
    pub path: PathBuf,
    /// The workspace's place inside it, where the user builds and tries deliveries.
    pub cwd: PathBuf,
    /// Trunk head the branches are merged onto, e.g. "1b42…".
    pub base: String,
    /// Commit checked out in the trial worktree, e.g. "9c1d…".
    pub head: String,
    /// Applied deliveries in order.
    pub entries: Vec<Integrated>,
    /// Every delivery the last rebuild was asked for, in order, including the ones left out
    /// (waiting or conflicting); the rebuild is redone when this list changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tried: Vec<Integrated>,
}

/// One delivery applied in the trial worktree, e.g. c4 at head 3f2a.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Integrated {
    /// Change the patch belongs to, e.g. "c4".
    pub change_id: String,
    /// Delivery head, so a redelivery of the same change is noticed, e.g. "3f2a…".
    pub head: String,
}

/// One delivery round of a change and its verdict, e.g. round 2 pending.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// Increasing round number, scoped to the change, e.g. 2.
    pub round: u64,
    /// Delivery summary, e.g. "导出按钮完成".
    pub summary: String,
    /// The delivered branch head it is about, e.g. "3f2a…": a verdict is on this commit, and only
    /// this commit lands.
    pub head: String,
    /// Outstanding approval or the recorded disposition.
    pub status: ReviewStatus,
    /// Unix milliseconds when it was handed in.
    #[serde(default)]
    pub at: u64,
    /// Why the change's M reads the diff and decides this round (only tests changed, or an
    /// `--on` / `--note` case), e.g. "改动全在测试路径".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager_review: Option<String>,
}

impl Review {
    /// The start of its commit for a mail or a reply, e.g. "3f2a9c1e7b".
    pub fn short_head(&self) -> &str {
        self.head.get(..10).unwrap_or(&self.head)
    }
}

/// Outcome of a delivery round, e.g. `Returned` with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    /// Waiting for a verdict.
    Pending,
    /// Accepted.
    Accepted,
    /// No verdict any more: the K delivered again, or the change was amended or cancelled.
    Superseded,
    /// Sent back for another pass.
    Returned {
        /// What to change, e.g. "导出缺少表头".
        feedback: String,
    },
}

/// A pause of the workspace's landings and `--cmd` runs until the user resumes it, e.g. a full
/// disk an M reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentPause {
    /// Who paused it: an M, "m1:k13", "gsdv", or
    /// [`EnvironmentPause::USER`].
    pub reported_by: String,
    /// Brief description of the fault and where execution stopped, e.g. "free disk 1.2 GB".
    pub reason: String,
    /// Unix milliseconds when the pause began.
    pub at: u64,
}

impl EnvironmentPause {
    /// `reported_by` of a pause the user made by hand.
    pub const USER: &str = "user";

    /// The banner line of the views. Example (English): m1:k13's "disk full" -> "NMK paused by
    /// m1:k13: disk full"; by hand -> "NMK paused by you".
    pub fn line(&self, language: crate::data::AppLanguage) -> String {
        if self.reported_by == Self::USER {
            return crate::i18n::text(language, "NMK paused by you").to_owned();
        }
        let who = format!("{}: {}", self.reported_by, self.reason);
        crate::i18n::text_with_arg(language, "NMK paused by {detail}", "{detail}", who)
    }
}
