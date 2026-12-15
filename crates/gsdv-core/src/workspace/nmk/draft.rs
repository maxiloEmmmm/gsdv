//! Durable N decisions confirmed by input and by the provider's user-message event.

use super::*;
pub(super) use crate::nmk_draft::{Action, Draft};
use crate::nmk_keys::Key;
use crate::{nmk_journal, nmk_mailbox::MailEntry, nmk_socket::Reply};
use serde_json::json;

/// The word the user types to send N's pending items.
pub const CONFIRM_WORD: &str = "done";

/// Whether a prompt is the confirm word, e.g. " Done " -> true.
fn is_confirm_word(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case(CONFIRM_WORD)
}

/// Edits accumulated from the user's keyboard route for one N.
#[derive(Default)]
pub struct Input {
    /// Bytes typed since the previous Enter or Ctrl-U.
    line: Vec<u8>,
    /// Whether the terminal could have edited the prompt outside this buffer.
    uncertain: bool,
    /// Pending provider confirmation.
    pending: Option<Candidate>,
}

/// The exact entries visible when the user supplied Enter.
struct Candidate {
    /// Timestamp used to constrain the provider message.
    time: chrono::DateTime<chrono::Utc>,
    /// Draft IDs present on Enter.
    ids: Vec<u64>,
}
impl WorkspaceRuntime {
    /// Queue a validated N decision and replace its previous version for the same target.
    pub(super) fn nmk_draft(&mut self, index: usize, actor: &str, action: Action) -> Reply {
        let state = &mut self.slots[index].data.nmk;
        // Accepting a round the user already confirmed with `done` is a no-op, not an error
        // (O-28): the N often repeats `accept` after `[NMK done]`.
        if let Action::Review {
            change,
            round,
            feedback: None,
        } = &action
            && let Some(found) = state.changes.get(change.as_str())
            && found.source_n == actor
            && found.reviews.iter().any(|review| {
                review.round == *round
                    && review.status == crate::nmk_model::NmkReviewStatus::Accepted
            })
        {
            return Ok(
                json!({"already": "accepted", "change": change, "round": round,
                "next": "这一轮已经验收通过（用户已输入 done），不需要再 accept；按 [NMK done] 报告的结果继续。"}),
            );
        }
        action.validate(state, actor)?;
        let label = action.label();
        let rows = state.drafts.entry(actor.to_owned()).or_default();
        rows.retain(|existing| existing.action.key() != action.key());
        rows.push(Draft {
            id: rand::random(),
            action,
        });
        self.mark_nmk_topology_dirty(index);
        Ok(json!({"pending": true, "draft": label, "next": "请用户检查待发出项后输入 done。"}))
    }

    /// Discard an N's draft by target ID, e.g. `discard c84`.
    pub(super) fn nmk_discard(&mut self, index: usize, actor: &str, target: &str) -> Reply {
        let Some(rows) = self.slots[index].data.nmk.drafts.get_mut(actor) else {
            return Err("No pending draft for this target".into());
        };
        let before = rows.len();
        rows.retain(|draft| draft.action.target() != target);
        if before == rows.len() {
            return Err("No pending draft for this target".into());
        }
        self.mark_nmk_topology_dirty(index);
        Ok(json!({"discarded": target}))
    }

    /// Remove the exact draft the user clicked, preserving any later replacement.
    pub(super) fn nmk_discard_clicked(&mut self, path: &Path, actor: &str, id: u64) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let Some(rows) = self.slots[index].data.nmk.drafts.get_mut(actor) else {
            return;
        };
        let before = rows.len();
        rows.retain(|draft| draft.id != id);
        if rows.len() != before {
            self.mark_nmk_topology_dirty(index);
            self.mark_render_dirty();
        }
    }

    /// Drop draft actions whose review, plan, or decision stopped being current.
    pub(super) fn nmk_prune_drafts(&mut self, index: usize) {
        let state = &mut self.slots[index].data.nmk;
        if state.drafts.is_empty() {
            return;
        }
        let mut drafts = std::mem::take(&mut state.drafts);
        let mut notices = Vec::new();
        drafts.retain(|actor, rows| {
            rows.retain(|draft| match draft.action.validate(state, actor) {
                Ok(()) => true,
                Err(reason) => {
                    notices.push((
                        actor.clone(),
                        format!("待发出项已失效：{}（{reason}）", draft.action.label()),
                    ));
                    false
                }
            });
            !rows.is_empty()
        });
        state.drafts = drafts;
        if !notices.is_empty() {
            self.mark_nmk_topology_dirty(index);
        }
        for (actor, message) in notices {
            self.nmk_notify(index, &actor, None, MailEntry::new(None, message));
        }
    }

    /// Track N's prompt line from the input route. A line that is exactly `done` (every key
    /// seen, nothing edited out of sight) ending this input with pending items is gsdv's own
    /// command (O-35): it returns the characters to erase from the prompt instead of submitting,
    /// busy or not, and the caller confirms the items. A line gsdv could not follow opens a
    /// candidate that the provider's user-message event later confirms.
    /// Example: d,o,n,e,Enter with one draft -> Some(4); "通过" + Enter -> None.
    pub(super) fn nmk_observe_draft_keys(
        &mut self,
        path: &Path,
        actor: &str,
        kind: AgentKind,
        keys: &[Key],
    ) -> Option<usize> {
        if crate::nmk_model::NmkRole::of(actor) != Some(crate::nmk_model::NmkRole::N) {
            return None;
        }
        let index = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|workspace| workspace.path == path)?;
        let mut intercepted = None;
        let slot = &mut self.slots[index];
        let state = &slot.data.nmk;
        let input = slot
            .nmk
            .get_or_insert_default()
            .draft_input
            .entry(actor.to_owned())
            .or_default();
        let last = keys.len().saturating_sub(1);
        for (at, &key) in keys.iter().enumerate() {
            match key {
                Key::Enter => {
                    let typed = String::from_utf8_lossy(&input.line).into_owned();
                    let certain = !input.uncertain && is_confirm_word(&typed);
                    let confirmable = input.uncertain || is_confirm_word(&typed);
                    input.line.clear();
                    input.uncertain = false;
                    let time = chrono::Utc::now();
                    // Drafts are sent and this N's block items continued by the same done,
                    // except holds that wait for a decision or change: gsdv releases those by
                    // itself, and only their own [Continue] lets the K go on without it.
                    let ids: Vec<u64> = state
                        .drafts
                        .get(actor)
                        .into_iter()
                        .flatten()
                        .map(|draft| draft.id)
                        .chain(
                            state
                                .blocks()
                                .filter(|(_, change, block)| {
                                    change.source_n == actor && block.waits_for.is_empty()
                                })
                                .map(|(_, _, block)| block.id),
                        )
                        .collect();
                    if certain && at == last && !ids.is_empty() {
                        // gsdv runs it now; the provider never sees this line.
                        input.pending = Some(Candidate { time, ids });
                        intercepted = Some(typed.chars().count());
                        continue;
                    }
                    input.pending =
                        (!ids.is_empty() && confirmable).then_some(Candidate { time, ids });
                    let Some(candidate) = &input.pending else {
                        continue;
                    };
                    let Some(session) = state.session(actor, kind).map(str::to_owned) else {
                        continue;
                    };
                    if kind == AgentKind::Codex {
                        let actor = actor.to_owned();
                        let path = path.to_owned();
                        let time = candidate.time;
                        let tx = self.app_event_tx.clone();
                        crate::task::spawn_on(&self.background_runtime, async move {
                            if let Some(prompt) =
                                crate::session_stream::next_codex_user_input(&session, time).await
                            {
                                (tx)(RuntimeEvent::DraftPrompt(path, actor, Some(time), prompt));
                            }
                        });
                    }
                }
                Key::Erase => {
                    if input.line.pop().is_some_and(|byte| !byte.is_ascii()) {
                        input.uncertain = true;
                    }
                }
                Key::Clear => {
                    input.line.clear();
                    input.uncertain = false;
                }
                Key::Byte(byte) if input.line.len() < 4096 => input.line.push(byte),
                Key::Byte(_) | Key::Other => input.uncertain = true,
            }
        }
        intercepted
    }

    /// Apply only the draft generations that were present before the verified user submission.
    pub(super) fn nmk_confirm_drafts(
        &mut self,
        path: &Path,
        actor: &str,
        time: Option<chrono::DateTime<chrono::Utc>>,
        prompt: &str,
    ) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let Some(input) = self
            .nmk_view_mut(path)
            .and_then(|view| view.draft_input.get_mut(actor))
        else {
            return;
        };
        let Some(pending) = input.pending.as_ref() else {
            return;
        };
        if time.is_some_and(|time| time != pending.time) {
            return;
        }
        let candidate = input.pending.take().expect("pending checked");
        if !is_confirm_word(prompt)
            || chrono::Utc::now()
                .signed_duration_since(candidate.time)
                .num_seconds()
                >= 10
            || self.slots[index].data.nmk.environment_pause.is_some()
            || *self.workspace_store_paused.borrow()
        {
            return;
        }
        let rows = self.slots[index]
            .data
            .nmk
            .drafts
            .entry(actor.to_owned())
            .or_default();
        let mut picked = Vec::new();
        rows.retain(|draft| {
            if candidate.ids.contains(&draft.id) {
                picked.push(draft.action.clone());
                false
            } else {
                true
            }
        });
        let held: Vec<(String, u64)> = self.slots[index]
            .data
            .nmk
            .blocks()
            .filter(|(_, change, block)| {
                // A hold that came to wait for something after Enter is passed over too.
                change.source_n == actor
                    && block.waits_for.is_empty()
                    && candidate.ids.contains(&block.id)
            })
            .map(|(id, _, block)| (id.to_owned(), block.id))
            .collect();
        if picked.is_empty() && held.is_empty() {
            return;
        }
        let mut results: Vec<String> = self
            .nmk_continue_all(index, held)
            .into_iter()
            .map(|(change, result)| match result {
                Ok(label) => format!("已继续 {label}"),
                Err(error) => format!("跳过 {change}（{error}）"),
            })
            .collect();
        for action in picked {
            let label = action.label();
            let result = action
                .validate(&self.slots[index].data.nmk, actor)
                .and_then(|()| match action {
                    Action::Review {
                        change,
                        round,
                        feedback,
                    } => self
                        .resolve_nmk_review(index, actor, &change, round, feedback.as_deref())
                        .map(|_| ()),
                    Action::Amend { change, text, .. } => {
                        self.nmk_amend(index, actor, &change, &text).map(|_| ())
                    }
                    Action::Answer { decision, text } => {
                        self.answer_nmk_decision(index, actor, &decision, &text)
                    }
                });
            results.push(match result {
                Ok(()) => format!("已发出 {label}"),
                Err(error) => format!("跳过 {label}（{error}）"),
            });
        }
        self.mark_nmk_topology_dirty(index);
        nmk_journal::record(
            path,
            nmk_journal::NmkEvent::Done,
            json!({"agent": actor, "items": results}),
        );
        // Visible right away, also while the N's turn still runs (O-35).
        self.push_toast(format!("done：{}", results.join("；")), ToastLevel::Success);
        self.nmk_notify(
            index,
            actor,
            None,
            MailEntry::new(None, format!("[NMK done] {}", results.join("。"))),
        );
    }
}
