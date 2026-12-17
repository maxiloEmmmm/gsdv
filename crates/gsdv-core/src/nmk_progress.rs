//! The read-only progress view: per intent line, one line per change saying where it is
//! (developing, verifying, waiting for what, landed, failed on which case), how long it has
//! been there and how many other changes wait on it. Derived from the ledger each time; the
//! one thing stored is when each change entered its current state ([`stamp`] is its only
//! writer). The reply area's 进度 tab and an N's `show` read it.
use crate::data::AppLanguage;
use crate::nmk_block::{BlockedAction, WaitTarget};
use crate::nmk_model::{NmkChange, NmkRequirement, NmkState};
use crate::workspace::nmk::coord::{self, Phase};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Finished changes (landed or cancelled) kept per line, newest first, e.g. the sixth oldest
/// landed change of a line is left out.
pub const FINISHED_KEPT: usize = 5;

/// Where one change is, as the progress view says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "detail")]
pub enum ChangeState {
    /// Submitted, no K on it yet.
    Queued,
    /// A K works on it.
    Developing,
    /// Its Suite gate runs, or its delivery is being put together.
    Verifying,
    /// Its N judges a delivery gsdv did not accept by itself.
    Accepting,
    /// Accepted, landing on its target branch.
    Landing,
    /// Waiting for changes to land or decisions to be answered, e.g. "c13、d7".
    Waiting(String),
    /// Waiting for an intent written at its anchor.
    NoIntent,
    /// Held by gsdv until its N continues it, with the reason's first line.
    Held(String),
    /// Its last Suite gate failed and its K is on it again: the failed cases, e.g. "a/r4p2".
    Failed(String),
    /// Landed on its target branch.
    Landed,
    /// Cancelled by its N.
    Cancelled,
}

/// When a change entered the state the progress view shows, e.g. {state: "waiting", at: …}.
/// Stored on the change; [`stamp`] is its only writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkStateSince {
    /// The state's key ([`ChangeState::key`]), e.g. "waiting".
    pub state: String,
    /// Unix milliseconds when the change entered it.
    pub at: u64,
}

/// One change of a line, e.g. ("c4", "导出按钮", Developing, 30 minutes, blocking 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProgressLine {
    /// The change, e.g. "c4".
    pub change: String,
    /// The title of its step (or other node), e.g. "导出按钮".
    pub step: String,
    /// Where it is.
    #[serde(flatten)]
    pub state: ChangeState,
    /// Whole minutes it has been in that state, e.g. 1200 for 20 hours.
    pub in_state_minutes: u64,
    /// Other open changes whose hold waits for this one, e.g. 7; 0 is left out of the JSON.
    #[serde(skip_serializing_if = "is_zero")]
    pub blocking: usize,
}

/// Serde helper: leave a zero count out. Example: 0 -> true.
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// One intent line, e.g. "dark-mode" with its changes; None for changes without an intent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProgressGroup {
    /// The intent, e.g. Some("dark-mode").
    pub intent: Option<String>,
    /// Its changes: blockers first, the other open ones in submit order, then up to
    /// [`FINISHED_KEPT`] finished ones, newest first (see [`lines`]).
    pub changes: Vec<ProgressLine>,
}

/// Every intent line with its changes at `now` (unix ms). Inside a line, open changes that
/// other changes wait on come first (most waiters, then longest in their state), then the other
/// open ones in submit order, then finished ones. Lines holding such a blocker come first in
/// the same order; the rest in intent name order, changes without an intent last.
/// Example: c4 developing, c2 landed and c9 waiting for c4 under "export", c8 waiting for an
/// intent -> [export: [c4 开发中 挡住 1, c9 等 c4, c2 已合入], (none): [c8 等意图]].
pub fn lines(state: &NmkState, requirements: &[NmkRequirement], now: u64) -> Vec<ProgressGroup> {
    let blocking = waiters(state);
    let mut groups: Vec<ProgressGroup> = Vec::new();
    let mut ids: Vec<&String> = state.changes.keys().collect();
    ids.sort_by_key(|id| crate::nmk_scheduler::serial(id));
    for id in ids {
        let change = &state.changes[id];
        let at = match groups
            .iter()
            .position(|group| group.intent == change.intent)
        {
            Some(at) => at,
            None => {
                groups.push(ProgressGroup {
                    intent: change.intent.clone(),
                    changes: Vec::new(),
                });
                groups.len() - 1
            }
        };
        let step = requirements
            .iter()
            .find(|node| node.id == change.target())
            .map_or_else(|| change.target().to_owned(), |node| node.label.clone());
        let (shown, entered) = change_state(state, id, change);
        // The stamp counts while it names the state shown; before the first stamp, the
        // ledger's own time of the state, else now.
        let since = match &change.state_since {
            Some(mark) if mark.state == shown.key() => mark.at,
            _ => entered.unwrap_or(now),
        };
        groups[at].changes.push(ProgressLine {
            change: id.clone(),
            step,
            state: shown,
            in_state_minutes: now.saturating_sub(since) / 60_000,
            blocking: blocking.get(id.as_str()).copied().unwrap_or(0),
        });
    }
    for group in &mut groups {
        let (open, mut finished): (Vec<_>, Vec<_>) = std::mem::take(&mut group.changes)
            .into_iter()
            .partition(|line| !line.finished());
        let (mut blockers, rest): (Vec<_>, Vec<_>) =
            open.into_iter().partition(|line| line.blocking > 0);
        blockers.sort_by_key(|line| std::cmp::Reverse(line.weight()));
        finished.reverse();
        finished.truncate(FINISHED_KEPT);
        group.changes = blockers.into_iter().chain(rest).chain(finished).collect();
    }
    groups.sort_by(|a, b| {
        // A line's first change is its biggest blocker, if it has one.
        let top = |group: &ProgressGroup| {
            group
                .changes
                .first()
                .filter(|line| line.blocking > 0)
                .map(ProgressLine::weight)
        };
        top(b)
            .cmp(&top(a))
            .then_with(|| match (&a.intent, &b.intent) {
                (Some(a), Some(b)) => a.cmp(b),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
    });
    groups
}

/// How many open changes wait on each change: a hold of the waiter still lists it (`depend`,
/// M's `block --wait`, gsdv's holds with waits). A waiter counts once per change it waits on.
/// Example: c4 and c9 both `depend c2`, c9 also on d7 -> {c2: 2}.
fn waiters(state: &NmkState) -> BTreeMap<&str, usize> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (id, change) in &state.changes {
        if change.cancelled.is_some()
            || change.landed_at.is_some()
            || !coord::open_change(state, id, change)
        {
            continue;
        }
        let mut on: Vec<&str> = change
            .blocks
            .iter()
            .flat_map(|block| &block.waits_for)
            .filter(|target| !state.wait_done(target))
            .filter_map(|target| match target {
                WaitTarget::Change(other) if other != id => Some(other.as_str()),
                _ => None,
            })
            .collect();
        on.sort_unstable();
        on.dedup();
        for other in on {
            *counts.entry(other).or_default() += 1;
        }
    }
    counts
}

/// Record when each change entered the state the progress view shows: a change whose stamp
/// names another state (or has none) gets the current one, at the ledger's own time of that
/// state when it keeps one (a hold's `since`, a delivery's `at`, `landed_at`, the cancel's
/// `at`), else `now`. The only writer of [`NmkChange::state_since`]; returns whether it wrote.
/// Example: c4 stamped "developing", its K now `depend c2` (hold since T) -> {waiting, T}, true;
/// called again -> false.
pub fn stamp(state: &mut NmkState, now: u64) -> bool {
    let fresh: Vec<(String, NmkStateSince)> = state
        .changes
        .iter()
        .filter_map(|(id, change)| {
            let (shown, entered) = change_state(state, id, change);
            let key = shown.key();
            if change
                .state_since
                .as_ref()
                .is_some_and(|mark| mark.state == key)
            {
                return None;
            }
            let mark = NmkStateSince {
                state: key.to_owned(),
                at: entered.unwrap_or(now),
            };
            Some((id.clone(), mark))
        })
        .collect();
    let wrote = !fresh.is_empty();
    for (id, mark) in fresh {
        if let Some(change) = state.changes.get_mut(&id) {
            change.state_since = Some(mark);
        }
    }
    wrote
}

/// Where change `id` is, with the ledger's own time it got there when the ledger keeps one
/// (unix ms; 0 counts as none). Example: k2 working, last gate failed on a/r4p2 ->
/// (Failed("a/r4p2"), None); k5 `depend c13` since T -> (Waiting("c13"), Some(T)); landing
/// refused by uncommitted edits since T -> (Held("uncommitted edits touch src/a.rs"), Some(T)).
fn change_state(state: &NmkState, id: &str, change: &NmkChange) -> (ChangeState, Option<u64>) {
    let known = |at: u64| (at > 0).then_some(at);
    if let Some(cancel) = &change.cancelled {
        return (ChangeState::Cancelled, known(cancel.at));
    }
    if let Some(at) = change.landed_at {
        return (ChangeState::Landed, known(at));
    }
    if !coord::open_change(state, id, change) {
        // Accepted without anything to land (research, smoke).
        return (ChangeState::Landed, None);
    }
    for block in &change.blocks {
        let since = known(block.since);
        if let BlockedAction::Route { .. } = block.action {
            return (ChangeState::NoIntent, since);
        }
        let left = block.left(state);
        if !left.is_empty() {
            let what = crate::nmk_block::wait_ids(&left);
            return (ChangeState::Waiting(what), since);
        }
        if block.waits_for.is_empty() {
            let reason = block.reason.lines().next().unwrap_or_default().to_owned();
            return (ChangeState::Held(reason), since);
        }
    }
    let shown = match coord::phase(change) {
        Phase::Submitted => ChangeState::Queued,
        Phase::Working if change.suite.is_some() => ChangeState::Verifying,
        Phase::Working => match change.suite_failures.back() {
            Some(summary) => ChangeState::Failed(failed_cases(summary)),
            None => ChangeState::Developing,
        },
        Phase::Delivered => ChangeState::Verifying,
        Phase::Review => {
            let at = change.pending_review().map_or(0, |review| review.at);
            return (ChangeState::Accepting, known(at));
        }
        Phase::Landing => ChangeState::Landing,
    };
    (shown, None)
}

/// The failed or missing cases of a Suite summary, or its first line when it names none.
/// Example: "Failed: ; a/r4p2: Failed (刷新后丢失); a/k1: Passed\nEvidence: …" -> "a/r4p2";
/// "The candidate no longer merges: …" -> that line.
fn failed_cases(summary: &str) -> String {
    let first = summary.lines().next().unwrap_or_default();
    let names: Vec<&str> = first
        .split("; ")
        .filter_map(|part| {
            let (name, verdict) = part.rsplit_once(": ")?;
            let name = name.rsplit(": ").next().unwrap_or(name);
            (verdict.starts_with("Failed") || verdict.starts_with("Missing")).then_some(name)
        })
        .filter(|name| !name.is_empty() && *name != "Failed" && *name != "Missing")
        .collect();
    if names.is_empty() {
        first.chars().take(80).collect()
    } else {
        names.join("、")
    }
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
            Self::NoIntent => plain("Waiting for an intent"),
            Self::Held(reason) => with("Held: {detail}", reason),
            Self::Failed(cases) => with("Failed: {detail}", cases),
            Self::Landed => plain("Landed"),
            Self::Cancelled => plain("Cancelled"),
        }
    }

    /// Whether the line reads as trouble (failed or held), e.g. for a warning color.
    pub fn alarming(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::Held(_))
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
            Self::NoIntent => "no_intent",
            Self::Held(_) => "held",
            Self::Failed(_) => "failed",
            Self::Landed => "landed",
            Self::Cancelled => "cancelled",
        }
    }
}

impl ProgressLine {
    /// Where the change is. Example: "c24 环境准备 · 等 c19".
    pub fn text(&self, language: AppLanguage) -> String {
        format!(
            "{} {} · {}",
            self.change,
            self.step,
            self.state.text(language)
        )
    }

    /// How long an open change has been in its state and, when any, how many changes wait on
    /// it; None for a finished one. Example: (Chinese, 1200 minutes, 7) -> "已 20 小时 · 挡住 7 个";
    /// (English, 3, 0) -> "for 3 min".
    pub fn stuck(&self, language: AppLanguage) -> Option<String> {
        if self.finished() {
            return None;
        }
        let span = crate::nmk_replies::span_text(language, self.in_state_minutes);
        let mut text = crate::i18n::text_with_arg(language, "for {age}", "{age}", span);
        if self.blocking > 0 {
            let count = self.blocking.to_string();
            text.push_str(" · ");
            text.push_str(&crate::i18n::text_with_arg(
                language,
                "blocks {count}",
                "{count}",
                count,
            ));
        }
        Some(text)
    }

    /// The whole line. Example: "c24 环境准备 · 等 c19 · 已 20 小时 · 挡住 7 个";
    /// "c2 导出 · 已合入".
    pub fn full_text(&self, language: AppLanguage) -> String {
        match self.stuck(language) {
            Some(stuck) => format!("{} · {stuck}", self.text(language)),
            None => self.text(language),
        }
    }

    /// Landed or cancelled. Example: Landed -> true; Waiting("c2") -> false.
    pub fn finished(&self) -> bool {
        matches!(self.state, ChangeState::Landed | ChangeState::Cancelled)
    }

    /// Sort weight of a blocker: its waiters, then minutes in its state. Example: (7, 1200).
    fn weight(&self) -> (usize, u64) {
        (self.blocking, self.in_state_minutes)
    }
}

impl ProgressGroup {
    /// The group heading. Example: Some("export") -> "export"; None -> "未定意图".
    pub fn title(&self, language: AppLanguage) -> String {
        match &self.intent {
            Some(intent) => intent.clone(),
            None => crate::i18n::text(language, "No intent").to_owned(),
        }
    }
}
