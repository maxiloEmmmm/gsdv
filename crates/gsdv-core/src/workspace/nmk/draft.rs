//! Durable N decisions confirmed by input and by the provider's user-message event.

use super::*;
pub(super) use crate::nmk_draft::{Action, Draft};
use crate::nmk_draft_view::check_for_user;
use crate::nmk_keys::Key;
use crate::{nmk_mailbox::MailEntry, nmk_socket::Reply};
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
    /// Queue a validated N decision and replace its previous version for the same target;
    /// `for_user` is the N's `--for-user` text, required ([`check_for_user`]).
    /// Example: answer d3 with Some("超时定 30 秒") -> {"pending": true, "draft": "回答 d3 → m1：超时定 30 秒"}.
    pub(super) fn nmk_draft(
        &mut self,
        index: usize,
        actor: &str,
        action: Action,
        for_user: Option<&str>,
    ) -> Reply {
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
        let for_user = check_for_user(for_user)?;
        action.validate(state, actor)?;
        let rows = state.drafts.entry(actor.to_owned()).or_default();
        // A newer draft for the same key replaces the older one; a new draft for a target ends
        // an earlier discard of that target.
        let discard = matches!(action, Action::Discard { .. });
        rows.retain(|existing| {
            let replaced = existing.action.key().is_some() && existing.action.key() == action.key();
            let undone = !discard
                && matches!(existing.action, Action::Discard { .. })
                && existing.action.target() == action.target();
            !replaced && !undone
        });
        let draft = Draft {
            id: rand::random(),
            action,
            at: crate::file_sink::now_ms(),
            for_user: Some(for_user),
        };
        let label = draft.headline(&self.slots[index].data.nmk, self.nmk_requirements(index));
        self.slots[index]
            .data
            .nmk
            .drafts
            .entry(actor.to_owned())
            .or_default()
            .push(draft);
        self.mark_nmk_topology_dirty(index);
        Ok(json!({"pending": true, "draft": label,
            "next": "已进入待发出，不会立即生效。用户输入 done 后 gsdv 按待发出列表的顺序执行（规格修改最先，其次 amend，再发消息与结论）；请用户检查后输入 done。"}))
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
        if self.slots[index].data.nmk.drafts.is_empty() {
            return;
        }
        let mut drafts = std::mem::take(&mut self.slots[index].data.nmk.drafts);
        let state = &self.slots[index].data.nmk;
        let nodes = self.nmk_requirements(index);
        let mut notices = Vec::new();
        drafts.retain(|actor, rows| {
            rows.retain(|draft| match draft.action.validate(state, actor) {
                Ok(()) => true,
                Err(reason) => {
                    notices.push((
                        actor.clone(),
                        format!(
                            "待发出项已失效：{}（{reason}）",
                            draft.headline(state, nodes)
                        ),
                    ));
                    false
                }
            });
            !rows.is_empty()
        });
        self.slots[index].data.nmk.drafts = drafts;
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
                    // The same done sends this N's drafts, continues its holds and settles its
                    // handoffs: the items awaiting the user that the user settles here (holds
                    // waiting for a decision or change are not among them; gsdv releases those
                    // by itself).
                    let ids: Vec<u64> = crate::nmk_replies::awaiting_user_of(state, actor)
                        .into_iter()
                        .filter_map(|item| match item {
                            crate::nmk_replies::AwaitingItem::Draft(draft) => Some(draft.id),
                            crate::nmk_replies::AwaitingItem::Hold(_, block) => Some(block.id),
                            crate::nmk_replies::AwaitingItem::Handoff(_, handoff) => {
                                Some(handoff.id)
                            }
                            _ => None,
                        })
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
        // The drafts present at the Enter, in the order they run.
        let picked: Vec<u64> = crate::nmk_replies::drafts_of(&self.slots[index].data.nmk, actor)
            .into_iter()
            .map(|draft| draft.id)
            .filter(|id| candidate.ids.contains(id))
            .collect();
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
        let handed = self.slots[index]
            .data
            .nmk
            .handoffs
            .get(actor)
            .is_some_and(|list| list.iter().any(|h| candidate.ids.contains(&h.id)));
        if picked.is_empty() && held.is_empty() && !handed {
            return;
        }
        // One `done` at a time per N: its drafts run in order, some in the background.
        if self
            .nmk_view(path)
            .is_some_and(|view| view.done_runs.contains_key(actor))
        {
            self.push_toast(
                "done：上一次 done 还在执行，结束后再输入 done".to_owned(),
                ToastLevel::Warning,
            );
            return;
        }
        let mut results = self.nmk_handoffs_settled(index, actor, &candidate.ids);
        results.extend(
            self.nmk_continue_all(index, held)
                .into_iter()
                .map(|(change, result)| match result {
                    Ok(label) => format!("已继续 {label}"),
                    Err(error) => format!("跳过 {change}（{error}）"),
                }),
        );
        self.nmk_done_start(index, actor, picked, results);
    }

    /// The job of one spec draft of `actor`: the edit on its target, its new node under the ID
    /// the draft took. `planned` are the nodes `actor`'s queued drafts will create; this
    /// draft's own node is left out of them (that ID is its own, not taken).
    /// Example: add-step drafted as e5f6a7 into a task an earlier draft creates -> a job adding
    /// step e5f6a7 there.
    pub(super) fn nmk_spec_draft_job(
        &self,
        index: usize,
        actor: &str,
        target: &str,
        edit: &crate::nmk_spec::Edit,
        created: Option<&crate::nmk_draft::Created>,
        planned: &[crate::nmk_model::NmkRequirement],
    ) -> Result<super::spec::Job, String> {
        let own = created.map(|created| crate::nmk_model::child_n_id(target, &created.id));
        let others: Vec<crate::nmk_model::NmkRequirement> = planned
            .iter()
            .filter(|node| Some(&node.id) != own.as_ref())
            .cloned()
            .collect();
        Ok(self
            .nmk_spec_job(
                index,
                super::spec::SpecActor::Node(actor),
                target,
                edit.clone(),
                &others,
            )?
            .with_id(created.map(|created| created.id.clone())))
    }

    /// The jobs of `actor`'s queued spec drafts that write repository `rel`, in run order: a
    /// new spec draft is checked on top of them. A queued draft that no longer resolves makes
    /// the new one fail with its reason.
    /// Example: n-ws queued add-task retry (c3d4) in orbit -> [that job]; a new add-step into
    /// c3d4 is checked against the task file it writes.
    pub(super) fn nmk_queued_spec_jobs(
        &self,
        index: usize,
        actor: &str,
        planned: &[crate::nmk_model::NmkRequirement],
        rel: &Path,
    ) -> Result<Vec<super::spec::Job>, String> {
        let state = &self.slots[index].data.nmk;
        let nodes = self.nmk_requirements(index);
        let mut jobs = Vec::new();
        for draft in crate::nmk_replies::drafts_of(state, actor) {
            let Action::Spec {
                target,
                edit,
                created,
            } = &draft.action
            else {
                continue;
            };
            let job = self
                .nmk_spec_draft_job(index, actor, target, edit, created.as_ref(), planned)
                .map_err(|error| {
                    format!(
                        "an earlier pending draft ({}) no longer applies: {error}; discard or redraft it first",
                        draft.headline(state, nodes)
                    )
                })?;
            if job.rel() == rel {
                jobs.push(job);
            }
        }
        Ok(jobs)
    }
}
