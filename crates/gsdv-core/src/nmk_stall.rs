//! Stalls: open work that nothing will move. One rule, decided here: an agent gsdv does not run
//! (the repeat breaker stopped it, its process is gone or never connected), or whose provider
//! failed its last [`PROVIDER_STALL`] turns while gsdv backs off, while mail or open changes
//! wait on it is a stall at once; so is an open change whose K is not running, has no mail
//! queued and waits on nothing (nobody is working on it, however it got there: a tree given up,
//! a park, an older ledger's mechanism); with no such cause, open work while nothing at all moves
//! (no busy agent, no deliverable mail, no job or timer, nothing waiting for the user or an
//! N) is a stall once it has lasted [`QUIET_MS`]. The runtime gathers [`StallFacts`]; the
//! result lives in `NmkState::stalls` (its writer is the runtime's stall check) and the
//! 待确认 / 进度 tabs and an N's `show` read it.
use crate::data::AppLanguage;
use crate::nmk_model::NmkState;
use serde::Serialize;
use std::collections::BTreeMap;

/// How long nothing may move with open work before the catch-all stall shows, e.g. 2 minutes.
pub const QUIET_MS: u64 = 2 * 60 * 1000;

/// Why work does not move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "cause", content = "detail")]
pub enum StallCause {
    /// The repeat breaker stopped the agent and gsdv does not restart it again, with the reason,
    /// e.g. "3 turns in a row without new input or a new command".
    Breaker(String),
    /// The agent's process is not running (exited, failed to start or never connected) and
    /// nothing starts it, with what gsdv last saw, e.g. "exited with status 1".
    NotRunning(String),
    /// A K holds an open change but is not running, has no mail queued and waits on nothing,
    /// and nothing will start it: nobody is working on the change. With why it is down, e.g.
    /// "gave up its worktree" or "parked".
    Unattended(String),
    /// No known cause: nothing has moved for at least [`QUIET_MS`].
    NothingMoving,
    /// gsdv's deploys to a test machine keep failing while Ks wait for it, with the last error,
    /// e.g. "`sh deploy.sh 9eba316` exit status: 2：磁盘满".
    Deploy(String),
    /// A build gsdv deployed to a test machine never came up (its probe did not report it
    /// within the readiness bound) while Ks wait for it, with the error, e.g. "部署命令成功了，但
    /// 600 秒内探测没有报出 9eba316c（服务没有就绪）：…503".
    Unready(String),
    /// The provider failed the agent's last [`PROVIDER_STALL`] turns in a row and gsdv waits
    /// out the backoff before re-delivering, with the agent's status, e.g. "provider 繁忙，240
    /// 秒后重试（第 3 次）：Concurrency limit exceeded".
    Provider(String),
}

/// Provider failures in a row that make an agent a stall line: one or two transient 429s heal
/// within a minute, three (30 s + 60 s + 120 s of backoff) mean the provider is down for it.
pub const PROVIDER_STALL: u32 = 3;

/// One stall line, e.g. m1 stopped by the breaker blocking 6 messages and 5 changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NmkStall {
    /// The agent work waits on, e.g. Some("m1"); None for the catch-all.
    pub agent: Option<String>,
    /// The agent as the user sees it, e.g. "M1"; empty for the catch-all.
    pub label: String,
    /// Why nothing moves.
    #[serde(flatten)]
    pub cause: StallCause,
    /// Messages waiting for the agent (all waiting messages for the catch-all), e.g. 6.
    pub mails: usize,
    /// Open changes waiting on the agent (all open changes for the catch-all), e.g. 5.
    pub changes: usize,
    /// Unix ms since when the stall has been seen, e.g. the breaker trip.
    pub since: u64,
}

/// What the runtime knows that the ledger does not, gathered once per check.
#[derive(Debug, Default)]
pub struct StallFacts {
    /// Agents gsdv does not run and will not start by itself, with their label and cause,
    /// e.g. [("m1", "M1", Breaker(…))].
    pub halted: Vec<(String, String, StallCause)>,
    /// Waiting messages that wake their agent, per agent, e.g. {"m1": 6}.
    pub mails: BTreeMap<String, usize>,
    /// Something can still move by itself: a busy or starting agent, deliverable mail, a lane
    /// job, a gate, a worktree being prepared, a timer, a question to the user or an N's item.
    pub moving: bool,
    /// How long `moving` has been false with open work, in ms, e.g. 130_000.
    pub quiet_ms: u64,
    /// Now, unix ms.
    pub now: u64,
}

/// Whether the ledger has open work. Example: c4 developing -> true; all landed -> false.
pub fn open_work(state: &NmkState) -> bool {
    state.changes.values().any(|change| change.open())
}

/// Open changes that wait on `agent`: those it manages (M), holds or queues (K), or submitted
/// (N). Example: m1 managing c1..c5 open -> 5; k1 on c7 with c8 queued -> 2.
fn waiting_changes(state: &NmkState, agent: &str) -> usize {
    state
        .changes
        .values()
        .filter(|change| change.open())
        .filter(|change| {
            change.manager == agent
                || change.source_n == agent
                || change.worker_has_open_assignment(agent)
        })
        .count()
}

/// The stalls now, keeping each one's `since` from `previous` when it is the same stall.
/// Example: m1 tripped with 6 messages and 5 open changes -> [m1 Breaker 6/5]; nothing halted,
/// nothing moving for 3 minutes with c4 open -> [NothingMoving]; m1 halted but nothing waits
/// on it -> [].
pub fn detect(state: &NmkState, facts: &StallFacts, previous: &[NmkStall]) -> Vec<NmkStall> {
    let since = |agent: Option<&str>, cause: &StallCause| {
        previous
            .iter()
            .find(|stall| {
                stall.agent.as_deref() == agent
                    && std::mem::discriminant(&stall.cause) == std::mem::discriminant(cause)
            })
            .map_or(facts.now, |stall| stall.since)
    };
    let mut stalls: Vec<NmkStall> = facts
        .halted
        .iter()
        .filter_map(|(agent, label, cause)| {
            let mails = facts.mails.get(agent).copied().unwrap_or(0);
            let changes = waiting_changes(state, agent);
            (mails + changes > 0).then(|| NmkStall {
                agent: Some(agent.clone()),
                label: label.clone(),
                cause: cause.clone(),
                mails,
                changes,
                since: since(Some(agent), cause),
            })
        })
        .collect();
    // A machine whose deploys keep failing holds every K waiting for it (the commands' fix is
    // its registrant's; the user sees who waits).
    for (machine, failure, waiting) in crate::nmk_env::failing(state) {
        let cause = if failure.unready {
            StallCause::Unready(failure.error)
        } else {
            StallCause::Deploy(failure.error)
        };
        let label = format!("{machine} · {}", failure.component);
        let since = previous
            .iter()
            .find(|stall| {
                stall.label == label
                    && matches!(stall.cause, StallCause::Deploy(_) | StallCause::Unready(_))
            })
            .map_or(failure.since, |stall| stall.since);
        stalls.push(NmkStall {
            agent: None,
            label,
            cause,
            mails: 0,
            changes: waiting,
            since,
        });
    }
    // The catch-all only when no known cause explains the standstill.
    if stalls.is_empty() && !facts.moving && open_work(state) && facts.quiet_ms >= QUIET_MS {
        let cause = StallCause::NothingMoving;
        stalls.push(NmkStall {
            agent: None,
            label: String::new(),
            mails: facts.mails.values().sum(),
            changes: state.changes.values().filter(|c| c.open()).count(),
            since: since(None, &cause).min(facts.now.saturating_sub(facts.quiet_ms)),
            cause,
        });
    }
    stalls
}

impl NmkStall {
    /// The whole line in the user's words. Example: (Chinese, m1 Breaker, 6, 5) ->
    /// "M1 已被熔断停止 · 挡住 6 封信、5 项变更"; (English, NothingMoving for 3 min, 0, 4) ->
    /// "Work stalled: nothing has moved for 3 min · blocks 4 changes".
    pub fn text(&self, language: AppLanguage, now: u64) -> String {
        let head = self.head(language, now);
        match self.blocked(language) {
            Some(blocked) => format!("{head} · {blocked}"),
            None => head,
        }
    }

    /// What is stuck, without what waits on it. Example: (Chinese, m1 Breaker) ->
    /// "M1 已被熔断停止"; (English, NothingMoving for 3 min) -> "Work stalled: nothing has moved
    /// for 3 min".
    pub fn head(&self, language: AppLanguage, now: u64) -> String {
        let with = |source: &'static str, placeholder: &'static str, value: String| {
            crate::i18n::text_with_arg(language, source, placeholder, value)
        };
        match &self.cause {
            StallCause::Breaker(_) => with(
                "{label} stopped by the breaker",
                "{label}",
                self.label.clone(),
            ),
            StallCause::NotRunning(_) => {
                with("{label} is not running", "{label}", self.label.clone())
            }
            StallCause::Unattended(_) => with(
                "{label}: nobody is working on its change",
                "{label}",
                self.label.clone(),
            ),
            StallCause::Deploy(_) => with(
                "{label} deploy keeps failing",
                "{label}",
                self.label.clone(),
            ),
            StallCause::Unready(_) => with(
                "{label} did not come up after the deploy",
                "{label}",
                self.label.clone(),
            ),
            StallCause::Provider(_) => with(
                "{label} provider keeps failing",
                "{label}",
                self.label.clone(),
            ),
            StallCause::NothingMoving => {
                let minutes = now.saturating_sub(self.since) / 60_000;
                let span = crate::nmk_replies::span_text(language, minutes);
                with("Work stalled: nothing has moved for {age}", "{age}", span)
            }
        }
    }

    /// What waits on it, or None when nothing is counted. Example: (Chinese, 6, 5) ->
    /// Some("挡住 6 封信、5 项变更"); (English, 1, 4) -> Some("blocks 1 message, 4 changes").
    pub fn blocked(&self, language: AppLanguage) -> Option<String> {
        let with = |source: &'static str, placeholder: &'static str, value: String| {
            crate::i18n::text_with_arg(language, source, placeholder, value)
        };
        let mut parts = Vec::new();
        let counted = |count: usize, one: &'static str, many: &'static str| {
            with(
                if count == 1 { one } else { many },
                "{count}",
                count.to_string(),
            )
        };
        if self.mails > 0 {
            parts.push(counted(self.mails, "{count} message", "{count} messages"));
        }
        if self.changes > 0 {
            parts.push(counted(self.changes, "{count} change", "{count} changes"));
        }
        if parts.is_empty() {
            return None;
        }
        let separator = match language {
            AppLanguage::English => ", ",
            _ => "、",
        };
        Some(with("blocks {what}", "{what}", parts.join(separator)))
    }

    /// The hover text: the line and the cause's detail. Example: "M1 已被熔断停止 · … \n
    /// 3 turns in a row without new input or a new command".
    pub fn tip(&self, language: AppLanguage, now: u64) -> String {
        match &self.cause {
            StallCause::Breaker(detail)
            | StallCause::NotRunning(detail)
            | StallCause::Unattended(detail)
            | StallCause::Deploy(detail)
            | StallCause::Unready(detail)
            | StallCause::Provider(detail) => {
                format!("{}\n{detail}", self.text(language, now))
            }
            StallCause::NothingMoving => self.text(language, now),
        }
    }

    /// The agent a [重启] restarts, e.g. Some("m1"); None for the catch-all and for a provider
    /// failure (gsdv already retries it; a restart does not make the provider answer).
    pub fn restartable(&self) -> Option<&str> {
        if matches!(self.cause, StallCause::Provider(_)) {
            return None;
        }
        self.agent.as_deref()
    }
}
