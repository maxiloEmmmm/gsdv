//! The read-only progress view: per intent line, one line per change saying where it is
//! (developing, verifying, waiting for what, landed, failed on which case). Derived from the
//! ledger each time, never stored; the reply area's 进度 tab and an N's `show` read it.
use crate::data::AppLanguage;
use crate::nmk_block::BlockedAction;
use crate::nmk_model::{NmkChange, NmkRequirement, NmkState};
use crate::workspace::nmk::coord::{self, Phase};
use serde::Serialize;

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
    /// Waiting for something, e.g. "c13 合入" or "d7 答复" or "意图".
    Waiting(String),
    /// Held by gsdv until its N continues it, with the reason's first line.
    Held(String),
    /// Its last Suite gate failed and its K is on it again: the failed cases, e.g. "a/r4p2".
    Failed(String),
    /// Landed on its target branch.
    Landed,
    /// Cancelled by its N.
    Cancelled,
}

/// One change of a line, e.g. ("c4", "导出按钮", Developing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProgressLine {
    /// The change, e.g. "c4" (shown on hover).
    pub change: String,
    /// The title of its step (or other node), e.g. "导出按钮".
    pub step: String,
    /// Where it is.
    #[serde(flatten)]
    pub state: ChangeState,
}

/// One intent line, e.g. "dark-mode" with its changes; None for changes without an intent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProgressGroup {
    /// The intent, e.g. Some("dark-mode").
    pub intent: Option<String>,
    /// Its changes: open ones in submit order, then up to [`FINISHED_KEPT`] finished ones,
    /// newest first.
    pub changes: Vec<ProgressLine>,
}

/// Every intent line with its changes, intents in name order, changes without an intent last.
/// Example: c4 developing and c2 landed under "export", c8 waiting for an intent ->
/// [export: [c4 开发中, c2 已合入], (none): [c8 等意图]].
pub fn lines(state: &NmkState, requirements: &[NmkRequirement]) -> Vec<ProgressGroup> {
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
        groups[at].changes.push(ProgressLine {
            change: id.clone(),
            step,
            state: change_state(state, id, change),
        });
    }
    for group in &mut groups {
        let (open, mut finished): (Vec<_>, Vec<_>) = std::mem::take(&mut group.changes)
            .into_iter()
            .partition(|line| !matches!(line.state, ChangeState::Landed | ChangeState::Cancelled));
        finished.reverse();
        finished.truncate(FINISHED_KEPT);
        group.changes = open.into_iter().chain(finished).collect();
    }
    groups.sort_by(|a, b| match (&a.intent, &b.intent) {
        (Some(a), Some(b)) => a.cmp(b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    groups
}

/// Where change `id` is. Example: k2 working, last gate failed on a/r4p2 -> Failed("a/r4p2");
/// k5 `depend c13` -> Waiting("c13 合入"); landing refused by uncommitted edits ->
/// Held("uncommitted edits touch src/a.rs").
fn change_state(state: &NmkState, id: &str, change: &NmkChange) -> ChangeState {
    if change.cancelled.is_some() {
        return ChangeState::Cancelled;
    }
    if change.landed_at.is_some() {
        return ChangeState::Landed;
    }
    if !coord::open_change(state, id, change) {
        // Accepted without anything to land (research, smoke).
        return ChangeState::Landed;
    }
    for block in &change.blocks {
        if let BlockedAction::Route { .. } = block.action {
            return ChangeState::Waiting("意图".to_owned());
        }
        let left = block.left(state);
        if !left.is_empty() {
            let what: Vec<String> = left
                .iter()
                .map(|target| match target {
                    crate::nmk_block::WaitTarget::Change(id) => format!("{id} 合入"),
                    crate::nmk_block::WaitTarget::Decision(id) => format!("{id} 答复"),
                })
                .collect();
            return ChangeState::Waiting(what.join("、"));
        }
        if block.waits_for.is_empty() {
            let reason = block.reason.lines().next().unwrap_or_default().to_owned();
            return ChangeState::Held(reason);
        }
    }
    match coord::phase(change) {
        Phase::Submitted => ChangeState::Queued,
        Phase::Working if change.suite.is_some() => ChangeState::Verifying,
        Phase::Working => match change.suite_failures.back() {
            Some(summary) => ChangeState::Failed(failed_cases(summary)),
            None => ChangeState::Developing,
        },
        Phase::Delivered => ChangeState::Verifying,
        Phase::Review => ChangeState::Accepting,
        Phase::Landing => ChangeState::Landing,
    }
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
    /// The state in the user's words. Example: (Chinese, Waiting("c13 合入")) -> "等 c13 合入";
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
            Self::Landed => plain("Landed"),
            Self::Cancelled => plain("Cancelled"),
        }
    }

    /// Whether the line reads as trouble (failed or held), e.g. for a warning color.
    pub fn alarming(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::Held(_))
    }
}

impl ProgressLine {
    /// The line as the view shows it. Example: "导出按钮 · 开发中".
    pub fn text(&self, language: AppLanguage) -> String {
        format!("{} · {}", self.step, self.state.text(language))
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
