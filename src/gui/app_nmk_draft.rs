//! Durable N decisions confirmed by input and by the provider's user-message event.

use super::*;
use crate::gui::{nmk_journal, nmk_mailbox::MailEntry, nmk_socket::Reply};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// One queued N decision; the identifier distinguishes later replacements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Draft {
    /// Generation of this exact draft.
    id: u64,
    /// Command to execute after confirmation.
    action: Action,
}

/// An action awaiting the user's confirmation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) enum Action {
    /// Accept or return one review.
    Review {
        /// Change under review.
        change: String,
        /// Exact pending round.
        round: u64,
        /// Feedback when returning it.
        feedback: Option<String>,
    },
    /// Update requirements against the currently visible plan.
    Amend {
        /// Open change.
        change: String,
        /// Plan being revised.
        plan: u64,
        /// Amendment text.
        text: String,
    },
    /// Answer an open decision.
    Answer {
        /// Decision ID.
        decision: String,
        /// Answer text.
        text: String,
    },
}

impl Draft {
    /// Identify this draft generation from its rendered row.
    pub(in crate::gui) fn id(&self) -> u64 {
        self.id
    }

    /// The exact pending text for reply surfaces, e.g. a return with feedback.
    pub(in crate::gui) fn label(&self) -> String {
        self.action.label()
    }
}

impl Action {
    /// Key used to replace an earlier draft for the same target.
    fn key(&self) -> (&str, Option<u64>, bool) {
        match self {
            Self::Review { change, round, .. } => (change, Some(*round), false),
            Self::Amend { change, .. } => (change, None, false),
            Self::Answer { decision, .. } => (decision, None, true),
        }
    }

    /// Display the exact decision, e.g. `退回 c84 第 1 轮：修正冲突`.
    pub(super) fn label(&self) -> String {
        match self {
            Self::Review {
                change,
                round,
                feedback: None,
            } => format!("通过 {change} 第 {round} 轮"),
            Self::Review {
                change,
                round,
                feedback: Some(text),
            } => format!("退回 {change} 第 {round} 轮：{text}"),
            Self::Amend { change, text, .. } => format!("修订 {change}：{text}"),
            Self::Answer { decision, text } => format!("回答 {decision}：{text}"),
        }
    }

    /// Refuse a stale or unauthorized decision before storing or executing it.
    fn validate(&self, state: &crate::gui::nmk_model::NmkState, actor: &str) -> Result<(), String> {
        match self {
            Self::Review {
                change,
                round,
                feedback,
            } => {
                let change = state.changes.get(change).ok_or("Unknown change")?;
                if change.source_n != actor {
                    return Err("Only the originating requirement may review this change".into());
                }
                if change
                    .pending_review()
                    .is_none_or(|review| review.round != *round)
                {
                    return Err("This review round is no longer pending".into());
                }
                if feedback.as_ref().is_some_and(|text| text.trim().is_empty()) {
                    return Err("Return feedback is required".into());
                }
            }
            Self::Amend { change, plan, text } => {
                let change = state.changes.get(change).ok_or("Unknown change")?;
                if change.source_n != actor
                    || change.accepted()
                    || change.plan_round() != *plan
                    || text.trim().is_empty()
                {
                    return Err("Amend requires your open change and its current plan".into());
                }
            }
            Self::Answer { decision, text } => {
                let decision = state.decisions.get(decision).ok_or("Unknown decision")?;
                if decision.source_n != actor
                    || !state.decision_pending(decision)
                    || text.trim().is_empty()
                {
                    return Err("Answer requires your pending decision".into());
                }
            }
        }
        Ok(())
    }
}

/// Edits accumulated from the user's keyboard route for one N.
#[derive(Default)]
pub(super) struct Input {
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

impl GsdvGuiApp {
    /// Queue a validated N decision and replace its previous version for the same target.
    pub(super) fn nmk_draft(&mut self, index: usize, actor: &str, action: Action) -> Reply {
        let state = &mut self.workspaces[index].nmk;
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
        let Some(rows) = self.workspaces[index].nmk.drafts.get_mut(actor) else {
            return Err("No pending draft for this target".into());
        };
        let before = rows.len();
        rows.retain(|draft| draft.action.key().0 != target);
        if before == rows.len() {
            return Err("No pending draft for this target".into());
        }
        self.mark_nmk_topology_dirty(index);
        Ok(json!({"discarded": target}))
    }

    /// Remove the exact draft the user clicked, preserving any later replacement.
    pub(super) fn nmk_discard_clicked(&mut self, path: &Path, actor: &str, id: u64) {
        let Some(index) = self
            .workspaces
            .iter()
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let Some(rows) = self.workspaces[index].nmk.drafts.get_mut(actor) else {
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
        let state = &mut self.workspaces[index].nmk;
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
                        format!("待发出项已失效：{}（{reason}）", draft.label()),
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

    /// Observe input only on the native N terminal route, e.g. key bytes for `done\r`.
    pub(super) fn nmk_observe_draft_input(
        &mut self,
        path: &Path,
        actor: &str,
        kind: AgentKind,
        bytes: &[u8],
        paste: bool,
    ) {
        if !actor.starts_with("n-") {
            return;
        }
        let Some(index) = self
            .workspaces
            .iter()
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let state = &self.workspaces[index].nmk;
        let input = self
            .nmk_views
            .entry(path.to_owned())
            .or_default()
            .draft_input
            .entry(actor.to_owned())
            .or_default();
        for &byte in bytes {
            match byte {
                b'\r' | b'\n' if !paste => {
                    let typed = String::from_utf8_lossy(&input.line);
                    let confirmable = input.uncertain || typed.trim().eq_ignore_ascii_case("done");
                    input.line.clear();
                    input.uncertain = false;
                    let time = chrono::Utc::now();
                    input.pending = state
                        .drafts
                        .get(actor)
                        .filter(|rows| !rows.is_empty() && confirmable)
                        .map(|rows| Candidate {
                            time,
                            ids: rows.iter().map(|draft| draft.id).collect(),
                        });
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
                        self.background_runtime.spawn(async move {
                            if let Some(prompt) =
                                crate::gui::session_stream::next_codex_user_input(&session, time)
                                    .await
                            {
                                let _ = tx.send(AppEvent::NmkDraftPrompt(
                                    path,
                                    actor,
                                    Some(time),
                                    prompt,
                                ));
                            }
                        });
                    }
                }
                8 | 127 if !paste => {
                    if input.line.pop().is_some_and(|byte| !byte.is_ascii()) {
                        input.uncertain = true;
                    }
                }
                21 if !paste => {
                    input.line.clear();
                    input.uncertain = false;
                }
                32..=126 | 128..=255 if input.line.len() < 4096 => input.line.push(byte),
                _ => input.uncertain = true,
            }
        }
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
            .workspaces
            .iter()
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        let Some(input) = self
            .nmk_views
            .get_mut(path)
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
        if !prompt.trim().eq_ignore_ascii_case("done")
            || chrono::Utc::now()
                .signed_duration_since(candidate.time)
                .num_seconds()
                >= 10
            || self.workspaces[index].nmk.environment_pause.is_some()
            || *self.workspace_store_paused.borrow()
        {
            return;
        }
        let rows = self.workspaces[index]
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
        if picked.is_empty() {
            return;
        }
        let mut results = Vec::new();
        for action in picked {
            let label = action.label();
            let result = action
                .validate(&self.workspaces[index].nmk, actor)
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
        self.nmk_notify(
            index,
            actor,
            None,
            MailEntry::new(None, format!("[NMK done] {}", results.join("。"))),
        );
    }
}
