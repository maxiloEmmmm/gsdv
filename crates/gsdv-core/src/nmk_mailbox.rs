//! Per-agent inbox: hold NMK events while the agent works and hand them over as one turn.
//!
//! The mailbox never talks to a provider. The app flushes it when the agent is idle,
//! and records delivered hashes in the ledger so a replay cannot wake the agent again.
use std::time::Instant;

/// Repeats allowed before the breaker trips, e.g. the 3rd repeat of one message trips.
pub const MAX_REPEATS: u32 = 2;

/// One event waiting for its recipient, e.g. "result c4 plan 1 from k2".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailEntry {
    /// Content hash used for at-most-once delivery, e.g. xxh3("result c4 …").
    pub hash: u64,
    /// Change and plan the event belongs to; a newer plan or acceptance retires it.
    pub scope: Option<(String, u64)>,
    /// Digest line or block shown to the agent.
    pub text: String,
    /// False for recovery summaries, which legitimately repeat across restarts.
    pub dedupe: bool,
    /// The question to N this entry asks or withdraws, if any, e.g. Asked("d14").
    pub question: Option<Question>,
    /// False for a mention that only rides along with the next digest and never wakes anyone.
    pub wake: bool,
}

/// What an entry says about a question to N, so a question withdrawn before N saw it cancels
/// out with its withdrawal. Example: Asked("d14") then Withdrawn("d14") in one batch -> neither.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// The question itself, e.g. "decision d14 about c82 …".
    Asked(String),
    /// Its withdrawal, e.g. "decision d14 withdrawn by m1 …".
    Withdrawn(String),
}

/// Drop every question that is withdrawn in the same batch, together with its withdrawal:
/// the recipient never saw it, so there is nothing to answer or to explain. Returns the
/// remaining entries and the cancelled IDs. Example: [ask d14, delivery c82, withdraw d14]
/// -> ([delivery c82], ["d14"]).
pub fn cancel_withdrawn(entries: Vec<MailEntry>) -> (Vec<MailEntry>, Vec<String>) {
    let asked = |id: &str| {
        entries
            .iter()
            .any(|entry| matches!(&entry.question, Some(Question::Asked(asked)) if asked == id))
    };
    let cancelled: Vec<String> = entries
        .iter()
        .filter_map(|entry| match &entry.question {
            Some(Question::Withdrawn(id)) if asked(id) => Some(id.clone()),
            _ => None,
        })
        .collect();
    let kept = entries
        .into_iter()
        .filter(|entry| {
            !matches!(&entry.question, Some(Question::Asked(id) | Question::Withdrawn(id))
                if cancelled.contains(id))
        })
        .collect();
    (kept, cancelled)
}

impl MailEntry {
    /// Mark the question this entry asks or withdraws, e.g. entry.about(Question::Asked("d14")).
    pub fn about(self, question: Question) -> Self {
        Self {
            question: Some(question),
            ..self
        }
    }

    /// Build a deduplicated event, e.g. ("c4", 1, "result …") -> hash over scope and text.
    pub fn new(scope: Option<(&str, u64)>, text: String) -> Self {
        let key = match scope {
            Some((change, plan)) => format!("{change}\u{1f}{plan}\u{1f}{text}"),
            None => text.clone(),
        };
        Self {
            hash: xxhash_rust::xxh3::xxh3_64(key.as_bytes()),
            scope: scope.map(|(change, plan)| (change.to_owned(), plan)),
            text,
            dedupe: true,
            question: None,
            wake: true,
        }
    }

    /// A `tell` note: the change it names is context, not a filter, so it is hashed per change
    /// and plan like [`Self::new`] but never retired with them and always reaches its K.
    /// Example: (Some(("c6", 0)), "note from k6 about c6 …") -> scope None, c6 landed or not.
    pub fn note(context: Option<(&str, u64)>, text: String) -> Self {
        Self {
            scope: None,
            ..Self::new(context, text)
        }
    }

    /// A note for the agent's next digest that does not wake it, e.g. dirty paths after an N turn.
    pub fn mention(text: String) -> Self {
        Self {
            wake: false,
            ..Self::new(None, text)
        }
    }

    /// Tell a step's N its step was started (O-46): submit development now; one entry per start,
    /// so it is delivered once (online, or in its startup backlog).
    /// Example: started by n-…-ner8 at 01:43:33 -> "开工：提交开发（来源 n-…-ner8，…）…".
    pub fn development_request(step: &str, grant: &crate::nmk_model::NmkSubmitGrant) -> Self {
        let text = format!(
            "开工：提交开发（来源 {}，{}）。",
            grant.by,
            crate::file_sink::local_stamp(grant.at)
        );
        let key = format!("submit-grant\u{1f}{step}\u{1f}{}", grant.at);
        Self {
            hash: xxhash_rust::xxh3::xxh3_64(key.as_bytes()),
            ..Self::new(None, text)
        }
    }

    /// Tell a step's N that its start was withdrawn before it submitted (O-51); one entry per
    /// withdrawal, delivered once (online, or first thing when its session is resumed).
    /// Example: user Stop at 18:24:20 -> "[开工已撤回] 你之前收到的开工…".
    pub fn submit_revoked(step: &str, revocation: &crate::nmk_model::NmkSubmitRevocation) -> Self {
        let text = format!(
            "[开工已撤回] 你之前收到的开工（来源 {}，{}）已于 {} 撤回：{}。",
            revocation.grant.by,
            crate::file_sink::local_stamp(revocation.grant.at),
            crate::file_sink::local_stamp(revocation.at),
            revocation.why.reason_zh()
        );
        let key = format!("submit-revoked\u{1f}{step}\u{1f}{}", revocation.at);
        Self {
            hash: xxhash_rust::xxh3::xxh3_64(key.as_bytes()),
            ..Self::new(None, text)
        }
    }

    /// Tell the N that granted a step's submit permission what became of it (results go back
    /// to whoever started the work); one entry per result, delivered once (online, or in its
    /// startup backlog). Example: Lima submitted c22 -> "[已提交] Lima（root#p001/t001/llllll）
    /// 已提交为 c22（来自你的 start-steps）…"; Swipe stopped -> "[未提交] Swipe（…）…".
    pub fn grant_result(result: &crate::nmk_model::NmkGrantResult) -> Self {
        use crate::nmk_model::{NmkGrantOutcome, NmkGrantRevoke};
        // A bare N ID keeps a space before the Chinese that follows; "（…）" needs none.
        let step = if result.spec_id.is_empty() {
            format!("{} ", result.label)
        } else {
            format!("{}（{}）", result.label, result.spec_id)
        };
        let text = match &result.outcome {
            NmkGrantOutcome::Submitted { change } => {
                format!("[已提交] {step}已提交为 {change}（来自你的 start-steps）。")
            }
            NmkGrantOutcome::Withdrawn { why } => {
                let why = match why {
                    NmkGrantRevoke::StoppedByUser => "用户停止了它的 N",
                    NmkGrantRevoke::StepCompleted => "它已勾选完成",
                    NmkGrantRevoke::StepRemoved => "它已从规格里删除",
                };
                format!(
                    "[未提交] {step}的开工已撤回（{why}），你的 start-steps 不会再从它得到变更号。"
                )
            }
        };
        let key = format!("grant-result\u{1f}{}\u{1f}{}", result.step, result.at);
        Self {
            hash: xxhash_rust::xxh3::xxh3_64(key.as_bytes()),
            ..Self::new(None, text)
        }
    }

    /// Build a recovery summary that is exempt from dedupe, e.g. one per gsdv restart.
    pub fn recovery(text: String) -> Self {
        Self {
            hash: 0,
            scope: None,
            text,
            dedupe: false,
            question: None,
            wake: true,
        }
    }
}

/// What happened to a pushed entry, e.g. a replayed result -> Duplicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    /// Waiting for the next flush.
    Queued,
    /// Already pending or delivered; dropped without waking anyone.
    Duplicate,
    /// The same message came back more than [`MAX_REPEATS`] times.
    Tripped,
}

/// Inbox of one agent, e.g. m1 collects three results during a long turn.
#[derive(Debug, Default)]
pub struct Mailbox {
    /// Events in arrival order.
    pending: Vec<MailEntry>,
    /// Repeat counts per hash after the first delivery or queueing.
    repeats: std::collections::HashMap<u64, u32>,
    /// Arrival time of the oldest pending entry, for coalescing bursts.
    pub oldest: Option<Instant>,
    /// Consecutive failed provider handoffs of the current batch.
    pub failures: u32,
    /// A flush is in flight; new entries wait for its confirmation.
    pub in_flight: bool,
    /// The last batch handed to the provider, recorded at the handoff. A Claude receipt
    /// settles it; for Codex it waits for the turn that consumed it to end without a provider
    /// error (O-21). A failed receipt or a failed turn puts it back via [`Self::requeue_in_flight`].
    pub unconfirmed: Vec<MailEntry>,
    /// How the agent's last turn ended is being read from its rollout; the next flush waits
    /// so a new batch does not replace the one that turn may have lost.
    pub checking: bool,
    /// Consecutive turns the provider failed (429, overload, dropped stream).
    pub provider_failures: u32,
    /// No flush before this moment: the backoff after a provider failure.
    pub retry_at: Option<Instant>,
}

impl Mailbox {
    /// Queue an event unless it repeats, e.g. the same dispatch twice -> Duplicate, 4th time -> Tripped.
    pub fn push(&mut self, entry: MailEntry, delivered: bool) -> Push {
        if entry.dedupe && (delivered || self.pending.iter().any(|p| p.hash == entry.hash)) {
            let count = self.repeats.entry(entry.hash).or_default();
            *count += 1;
            return if *count > MAX_REPEATS {
                Push::Tripped
            } else {
                Push::Duplicate
            };
        }
        self.oldest.get_or_insert_with(Instant::now);
        self.pending.push(entry);
        Push::Queued
    }

    /// Put an undelivered batch back at the front, e.g. a provider timeout keeps order.
    pub fn requeue(&mut self, mut batch: Vec<MailEntry>) {
        batch.append(&mut self.pending);
        self.pending = batch;
        self.oldest.get_or_insert_with(Instant::now);
    }

    /// Put the batch handed to the provider back at the front, once: whichever of a failed
    /// receipt and a failed turn comes first takes it, the other finds nothing. `lead` (a note
    /// on why) goes first; batch entries it `replaces` and entries already waiting again are
    /// left out. Returns how many batch entries went back.
    /// Example: handed [note₁, a, b], pending [b], lead note₂ replacing note₁ ->
    /// pending [note₂, a, b], returns 1; called again -> nothing handed, returns 0.
    pub fn requeue_in_flight(
        &mut self,
        lead: Option<MailEntry>,
        replaces: impl Fn(&MailEntry) -> bool,
    ) -> usize {
        let batch: Vec<MailEntry> = std::mem::take(&mut self.unconfirmed)
            .into_iter()
            .filter(|entry| !replaces(entry) && !(entry.dedupe && self.contains(entry.hash)))
            .collect();
        let returned = batch.len();
        let again: Vec<MailEntry> = lead.into_iter().chain(batch).collect();
        if !again.is_empty() {
            self.requeue(again);
        }
        returned
    }

    /// Take every entry still relevant, e.g. drop a c4 plan 0 result after plan 1 starts.
    pub fn take(&mut self, relevant: impl Fn(&MailEntry) -> bool) -> Vec<MailEntry> {
        self.oldest = None;
        std::mem::take(&mut self.pending)
            .into_iter()
            .filter(|entry| relevant(entry))
            .collect()
    }

    /// Whether the assignment message of `change` is still waiting (not handed to the agent),
    /// e.g. "assignment c4 plan 1 …" queued while k2 is mid-turn -> true.
    pub fn holds_assignment(&self, change: &str) -> bool {
        self.pending.iter().any(|entry| {
            entry.scope.as_ref().is_some_and(|(id, _)| id == change)
                && entry.text.starts_with(crate::nmk_digest::ASSIGNMENT_HEADER)
        })
    }

    /// Whether an entry with this hash is already waiting, e.g. a queued delivery -> true.
    pub fn contains(&self, hash: u64) -> bool {
        self.pending.iter().any(|entry| entry.hash == hash)
    }

    /// Check for waiting work that should wake the agent, e.g. only mentions -> false.
    pub fn has_pending(&self) -> bool {
        self.pending.iter().any(|entry| entry.wake)
    }

    /// How many waiting entries would wake the agent, e.g. 6 amends and a mention -> 6.
    pub fn waiting(&self) -> usize {
        self.pending.iter().filter(|entry| entry.wake).count()
    }

    /// Drop waiting entries with these hashes, e.g. a withdrawn handoff not yet delivered.
    pub fn remove(&mut self, hashes: &[u64]) {
        self.pending.retain(|entry| !hashes.contains(&entry.hash));
        if self.pending.is_empty() {
            self.oldest = None;
        }
    }

    /// Forget everything, e.g. when a K is parked or the workspace pauses.
    pub fn clear(&mut self) {
        self.pending.clear();
        self.oldest = None;
        self.failures = 0;
        self.in_flight = false;
        self.unconfirmed.clear();
        self.checking = false;
        self.provider_failures = 0;
        self.retry_at = None;
    }

    /// Whether an entry with this hash was handed over and waits for its receipt or its turn's
    /// outcome, e.g. a re-sent dispatch while the turn that got the first copy still runs -> true.
    pub fn unconfirmed_contains(&self, hash: u64) -> bool {
        self.unconfirmed.iter().any(|entry| entry.hash == hash)
    }
}
