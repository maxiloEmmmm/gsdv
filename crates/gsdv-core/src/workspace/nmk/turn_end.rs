//! How a Codex turn ended, applied to the node and its mailbox (O-21 / O-26 / O-63). A
//! temporary provider failure (429, overload, concurrency limit, dropped stream) re-delivers
//! the batch that turn got after a backoff; a refused request (the model is not available)
//! is not retried: the node is not ready until the user changes its settings, and what the
//! user typed into that turn is shown as not sent. Nothing polls: one rollout read per turn end.
use super::*;
use crate::codex_turns::{Failure, TurnEnd};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkRole;
use serde_json::json;

/// First wait before re-delivering after a provider failure; doubles per failure up to
/// [`RETRY_MAX`]. Example: 30 s, 60 s, 120 s, … 600 s.
const RETRY_BASE: Duration = Duration::from_secs(30);

/// First words of the note that comes with a re-delivery after a provider failure.
pub(super) const PROVIDER_NOTE: &str = "上一轮被 provider 中断";

/// Longest wait between two re-deliveries after provider failures.
const RETRY_MAX: Duration = Duration::from_secs(600);

/// Start of a node's status after the provider refused its request (O-63).
const REJECTED: &str = "agent 未就绪";

/// How to fix a refused model that is the shared NMK setting (O-63).
const SHARED_FIX: &str = "在 NMK 设置里换模型后重新打开它";

/// How to fix a refused model the node sets itself (O-72): the NMK settings show the shared,
/// working model, so the user is pointed at the node's own override.
const NODE_FIX: &str = "这个节点有自己的模型设置：右键它 → Set model（或 Set model provider）改掉或清空覆盖，它会按新设置自动重启";

/// Longest typed line repeated in a status, in characters.
const UNSENT_CHARS: usize = 120;

/// Backoff after `failures` consecutive provider failures, e.g. `GSDV_NMK_PROVIDER_RETRY_SECS=1`
/// in E2E -> 1 s, 2 s, 4 s; default 30 s, 60 s, … capped at 10 min.
fn retry_delay(failures: u32) -> Duration {
    let base = std::env::var("GSDV_NMK_PROVIDER_RETRY_SECS")
        .ok()
        .and_then(|secs| secs.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map(Duration::from_secs)
        .unwrap_or(RETRY_BASE);
    base.saturating_mul(1 << failures.saturating_sub(1).min(16))
        .min(RETRY_MAX.max(base))
}

/// The status tail naming what the user typed into a failed turn (O-63), empty when nothing.
/// Example: ["加一个优先级字段"] -> "。未发送：「加一个优先级字段」（provider 没有处理，需要时重发）".
fn unsent_note(typed: &[String]) -> String {
    if typed.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = typed
        .iter()
        .map(|text| {
            let line = text.lines().next().unwrap_or_default();
            if line.chars().count() > UNSENT_CHARS || text.lines().nth(1).is_some() {
                format!("{}…", line.chars().take(UNSENT_CHARS).collect::<String>())
            } else {
                line.to_owned()
            }
        })
        .collect();
    format!(
        "。未发送：「{}」（provider 没有处理，需要时重发）",
        lines.join("」「")
    )
}

impl WorkspaceRuntime {
    /// Apply how an agent's turn ended (read from its rollout). A temporary provider failure
    /// keeps the work alive: the batch that turn got goes back to the front of the mailbox, M
    /// and K also get a note to continue, and one timer flushes again after the backoff; an
    /// N's own turn (nothing of gsdv's in it) is not re-sent. A refused request is not retried.
    /// Any other end confirms the batch and clears an earlier refusal.
    /// Example: k4's digest turn ended with "429 Too Many Requests" -> re-delivered in 30 s;
    /// n-ws's turn ended with "The 'gpt-6.3' model is not supported…" -> not ready, the typed
    /// line shown as not sent. The next turn is read from the records after this end.
    pub(super) fn nmk_turn_ended(
        &mut self,
        path: &Path,
        agent: &str,
        generation: u128,
        end: Option<(TurnEnd, chrono::DateTime<chrono::Utc>)>,
    ) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        // Where the refused model comes from (O-72): the node's own override, or the shared one.
        let fix = {
            let workspace = &self.slots[index].data;
            let kind = self.nmk_agent_kind(workspace, agent);
            let config = workspace.nmk.agent_config(agent);
            if config.model_override(kind).is_some() || config.provider_override(kind).is_some() {
                NODE_FIX
            } else {
                SHARED_FIX
            }
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let Some(live) = view
            .live
            .get_mut(agent)
            .filter(|live| live.generation == generation)
        else {
            return;
        };
        // This end is judged: the next turn's records come after it (records at its own
        // instant belong to it, hence one microsecond on).
        let end = end.map(|(end, at)| {
            live.rollout_from = live
                .rollout_from
                .max(at + chrono::TimeDelta::microseconds(1));
            end
        });
        // A connected node marked stalled was refused by the provider (O-63).
        let refused = live.registered && live.stalled;
        let Some(TurnEnd::Failed { message, typed }) = end else {
            // Completed, interrupted by the user, or no record: the batch was handled.
            if refused {
                live.stalled = false;
                view.statuses.remove(agent);
            }
            let mailbox = view.mailboxes.entry(agent.to_owned()).or_default();
            mailbox.checking = false;
            // While the batch's receipt is still out this may have been another turn (the
            // user's): the batch stays, a failed receipt puts it back, the next verdict settles it.
            if !mailbox.in_flight {
                mailbox.unconfirmed.clear();
            }
            mailbox.retry_at = None;
            if std::mem::take(&mut mailbox.provider_failures) > 0 || refused {
                view.statuses.remove(agent);
                self.mark_nmk_topology_dirty(index);
            }
            self.nmk_check_quiet_turn(index, agent);
            self.nmk_schedule_flush(path, agent);
            return;
        };
        let failure = Failure::of(&message);
        let reason = message.lines().next().unwrap_or_default().to_owned();
        let unsent = unsent_note(&typed);
        let mailbox = view.mailboxes.entry(agent.to_owned()).or_default();
        mailbox.checking = false;
        // The batch this turn got, recorded at the handoff even if its receipt is still out;
        // a failed receipt that came first already put it back (then it is empty here).
        let handed = !mailbox.unconfirmed.is_empty();
        // The ledger delta of the lost digest is not in the batch: M's next digest starts
        // from the whole ledger again.
        view.digest_lines.remove(agent);
        if !failure.retried() {
            // Retrying gets the same answer: keep the batch for after the fix, show why.
            let mailbox = view.mailboxes.entry(agent.to_owned()).or_default();
            mailbox.provider_failures = 0;
            mailbox.retry_at = None;
            let events = mailbox.requeue_in_flight(None, |_| false);
            if let Some(live) = view.live.get_mut(agent) {
                live.stalled = true;
            }
            let status = format!("{REJECTED}（{}）：{reason}；{fix}{unsent}", failure.label());
            view.statuses.insert(agent.to_owned(), status.clone());
            nmk_journal::record(
                path,
                NmkEvent::NotReady,
                json!({"agent": agent, "rejected": reason, "events": events, "unsent": typed}),
            );
            self.push_toast(format!("{agent}: {status}"), ToastLevel::Warning);
            self.mark_nmk_topology_dirty(index);
            return;
        }
        // An N's own turns are the user's: nothing of gsdv's to re-deliver, and gsdv does not
        // re-send what the user typed. M and K carry on by themselves, so they are told to
        // continue even without a batch.
        let worker = NmkRole::of(agent) != Some(NmkRole::N);
        let mailbox = view.mailboxes.entry(agent.to_owned()).or_default();
        mailbox.provider_failures += 1;
        let failures = mailbox.provider_failures;
        if !worker && !handed {
            mailbox.retry_at = None;
            let status = format!(
                "{}：{reason}；这一轮没有完成，gsdv 不会自动重试{unsent}",
                failure.label()
            );
            view.statuses.insert(agent.to_owned(), status.clone());
            nmk_journal::record(
                path,
                NmkEvent::ProviderFailed,
                json!({"agent": agent, "kind": failure.label(), "reason": reason,
                    "unsent": typed}),
            );
            self.push_toast(format!("{agent}: {status}"), ToastLevel::Warning);
            self.mark_nmk_topology_dirty(index);
            return;
        }
        let delay = retry_delay(failures);
        mailbox.retry_at = Some(Instant::now() + delay);
        let note = MailEntry::recovery(format!(
            "{PROVIDER_NOTE}（{}：{reason}）。gsdv 重新投递这一轮的消息：先看台账与工作区现状再继续，已经成功的命令不要重复。",
            failure.label()
        ));
        // The note of an earlier failure is replaced, not repeated.
        let events = mailbox.requeue_in_flight(Some(note), |entry| {
            !entry.dedupe && entry.text.starts_with(PROVIDER_NOTE)
        });
        let status = format!(
            "{}，{} 秒后重试（第 {failures} 次）：{reason}{unsent}",
            failure.label(),
            delay.as_secs()
        );
        view.statuses.insert(agent.to_owned(), status.clone());
        nmk_journal::record(
            path,
            NmkEvent::ProviderRetry,
            json!({"agent": agent, "failures": failures, "delay_ms": delay.as_millis() as u64,
                "kind": failure.label(), "reason": reason, "events": events}),
        );
        if failures == 1 {
            self.push_toast(format!("{agent}: {status}"), ToastLevel::Warning);
        }
        self.mark_nmk_topology_dirty(index);
        // One timer per failure, not polling: the flush after it re-delivers.
        let tx = self.app_event_tx.clone();
        let (path, agent) = (path.to_owned(), agent.to_owned());
        crate::task::spawn_on(&self.background_runtime, async move {
            tokio::time::sleep(delay).await;
            (tx)(RuntimeEvent::Flush(path, agent));
        });
    }
}
