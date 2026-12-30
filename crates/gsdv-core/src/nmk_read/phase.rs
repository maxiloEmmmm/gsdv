//! What a piece of work spends its time on, as the overview colors it ([`Phase`]) with the
//! reason ([`Why`]): [`change_state`] read once more with what only the user can clear (a
//! question about it, its M down, a landing held, the workspace paused).
use super::{change_state, needs_m};
use crate::nmk_block::{PREREQ_PREFIX, WaitTarget};
use crate::nmk_ledger::{Change, Ledger, MergeStatus, QState, ReviewStatus, short_step};
use crate::nmk_progress::ChangeState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The color of a bar, e.g. Dev while its K works on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// 开发: its K works on it, the first time or again.
    Dev,
    /// 验证: its `--cmd` cases run or its delivery is being reviewed.
    Verify,
    /// 合入: it lands.
    Land,
    /// 等你: it waits for an answer of the user.
    You,
    /// 卡住: nothing moves until the user does something.
    Stuck,
    /// 等: it waits for other work or for a K.
    Wait,
}

impl Phase {
    /// Every phase, in the order of a change's life.
    pub const ALL: [Self; 6] = [
        Self::Dev,
        Self::Verify,
        Self::Land,
        Self::You,
        Self::Stuck,
        Self::Wait,
    ];

    /// The phase as the journal and the web write it, e.g. Dev -> "dev".
    pub fn key(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Verify => "verify",
            Self::Land => "land",
            Self::You => "you",
            Self::Stuck => "stuck",
            Self::Wait => "wait",
        }
    }
}

/// Why an M cannot work, e.g. Exited("exit 1").
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Down {
    /// Stopped by its main dialogue or the user.
    Stopped,
    /// Its process ended or did not start, with the status, e.g. "exit 1".
    Exited(String),
    /// Commits in its repositories have no git identity.
    Identity,
    /// Its process never registered, e.g. held by a login dialog.
    Unconnected,
    /// The workspace's test-machine lease is not settled: gsdv starts no M.
    Lease,
}

/// Why a piece of work is in its phase, e.g. Case("重名") for the development after a failure.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Its last `--cmd` run failed on the case with this title, e.g. "重名".
    Case(String),
    /// Its last verification failed otherwise, e.g. "候选不再能合入：…".
    Failed(String),
    /// Its M sent it back, with the feedback's first line, e.g. "导出缺少表头".
    Returned(String),
    /// It no longer merged into its target branch.
    Conflict,
    /// It waits for this question, e.g. "重名覆盖还是改名？".
    Question(String),
    /// gsdv could not go on, in its words, e.g. "提交或还原 a.go（…）".
    Held(String),
    /// Its M cannot work, e.g. {m: "m1", down: Stopped}.
    Down {
        /// The M, e.g. "m1".
        m: String,
        /// What is wrong with it.
        down: Down,
    },
    /// The workspace is paused, with the reason, e.g. "磁盘满".
    Paused(String),
    /// It waits for these changes to land, or these steps to be done, e.g. ["c7"], ["api#b2"].
    Changes(Vec<String>),
    /// Its landing waits for unfinished prerequisites, in gsdv's words.
    Prerequisites(String),
    /// Opened, no K on it yet.
    Unclaimed,
    /// Its document is inactive.
    Inactive,
    /// What an M's own mark says, e.g. "目标分支落后远端：…" (a row of the M, not of a change).
    Mark(String),
}

/// A phase with its reason, e.g. {Dev, Some(Case("重名"))}.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Stage {
    /// The phase.
    pub phase: Phase,
    /// Its reason; None for plain work, e.g. the first development.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
}

impl Stage {
    /// A phase without a reason, e.g. plain(Land).
    pub fn plain(phase: Phase) -> Self {
        Self { phase, why: None }
    }

    /// A phase with its reason, e.g. because(Wait, Unclaimed).
    pub fn because(phase: Phase, why: Why) -> Self {
        Self {
            phase,
            why: Some(why),
        }
    }
}

/// The first pending question about open change `id` that keeps it waiting: one asked on it, or
/// one it waits for. Example: k13 asked d7 on c34 -> Some("d7"); answered -> None.
pub fn asked<'a>(ledger: &'a Ledger, id: &str, change: &'a Change) -> Option<&'a str> {
    let waited = change
        .blocks
        .iter()
        .flat_map(|block| &block.waits_for)
        .filter_map(|target| match target {
            WaitTarget::Question(question) => Some(question.as_str()),
            WaitTarget::Change(_) => None,
        });
    let about = ledger
        .questions
        .iter()
        .filter(|(_, question)| question.change.as_deref() == Some(id))
        .map(|(question, _)| question.as_str());
    waited
        .chain(about)
        .filter(|question| {
            ledger
                .questions
                .get(*question)
                .is_some_and(|question| question.state == QState::Pending)
        })
        .min_by_key(|question| super::serial(question))
}

/// The phase of open change `id` with its reason; None once it is closed. `down` holds each M
/// that cannot work, `case` gives a case's title by step and case ID. Example: c34 developing,
/// d7 pending on it -> You because of d7's text; its M stopped -> Stuck; its landing held by an
/// edited a.go -> Stuck; its last run failed on r4p2 -> Dev because of 「重名」.
pub fn stage(
    ledger: &Ledger,
    down: &BTreeMap<String, Down>,
    case: &dyn Fn(&str, &str) -> Option<String>,
    id: &str,
    change: &Change,
) -> Option<Stage> {
    let state = change_state(ledger, id, change).0;
    // gsdv verifies and lands on whatever the user has not answered yet.
    let by_gsdv = !needs_m(ledger, id, change)
        && matches!(
            state,
            ChangeState::Verifying | ChangeState::Landing | ChangeState::Accepting
        );
    if !by_gsdv
        && change.is_open()
        && let Some(question) = asked(ledger, id, change)
    {
        let text = first_line(&ledger.questions[question].text);
        return Some(Stage::because(Phase::You, Why::Question(text)));
    }
    if needs_m(ledger, id, change)
        && !matches!(state, ChangeState::Held(_))
        && let Some(why) = down.get(&change.m)
    {
        let why = Why::Down {
            m: change.m.clone(),
            down: why.clone(),
        };
        return Some(Stage::because(Phase::Stuck, why));
    }
    if let (ChangeState::Verifying | ChangeState::Landing, Some(pause)) =
        (&state, &ledger.environment_pause)
    {
        let why = Why::Paused(first_line(&pause.reason));
        return Some(Stage::because(Phase::Stuck, why));
    }
    Some(match state {
        ChangeState::Landed | ChangeState::Cancelled => return None,
        ChangeState::Inactive => Stage::because(Phase::Wait, Why::Inactive),
        ChangeState::Queued => Stage::because(Phase::Wait, Why::Unclaimed),
        ChangeState::Waiting(_) => {
            let steps = change.joint_wait.iter().flat_map(|wait| &wait.left);
            let changes = change
                .blocks
                .iter()
                .flat_map(|block| &block.waits_for)
                .filter(|target| !ledger.wait_done(target))
                .map(|target| target.id().to_owned())
                .chain(steps.map(|step| short_step(step)))
                .collect();
            Stage::because(Phase::Wait, Why::Changes(changes))
        }
        ChangeState::Held(reason) => match reason.strip_prefix(PREREQ_PREFIX) {
            Some(left) => Stage::because(Phase::Wait, Why::Prerequisites(left.to_owned())),
            None => Stage::because(Phase::Stuck, Why::Held(reason)),
        },
        ChangeState::Verifying | ChangeState::Accepting => Stage::plain(Phase::Verify),
        ChangeState::Landing => Stage::plain(Phase::Land),
        ChangeState::Failed(what) => {
            let why = case(&change.node, &what).map_or(Why::Failed(what), Why::Case);
            Stage::because(Phase::Dev, why)
        }
        ChangeState::Developing => Stage {
            phase: Phase::Dev,
            why: sent_back(change),
        },
    })
}

/// Why a change without a delivery in play is developed again. Example: round 1 returned with
/// "导出缺少表头" -> Some(Returned("导出缺少表头")); its first development -> None.
fn sent_back(change: &Change) -> Option<Why> {
    if let Some(delivery) = &change.delivery
        && matches!(delivery.merge, MergeStatus::Conflict { .. })
    {
        return Some(Why::Conflict);
    }
    match &change.reviews.last()?.status {
        ReviewStatus::Returned { feedback } => Some(Why::Returned(first_line(feedback))),
        _ => None,
    }
}

/// The first line of a text, trimmed, e.g. "a\nb" -> "a".
fn first_line(text: &str) -> String {
    text.trim().lines().next().unwrap_or_default().to_owned()
}
