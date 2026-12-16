//! Drive off-thread requirement auditing from an N's authenticated turn.

use super::*;
use crate::{nmk_audit, nmk_journal, nmk_mailbox::MailEntry, nmk_model::NmkRole};
use serde_json::json;

/// A captured N turn with its pending snapshot.
pub struct Turn {
    /// Provider transcript time bounds begin here.
    start: chrono::DateTime<chrono::Utc>,
    /// Previously dirty paths and the starting Git head.
    baseline: tokio::sync::oneshot::Receiver<anyhow::Result<nmk_audit::Baseline>>,
}
impl WorkspaceRuntime {
    /// Repository and spec checkout an N's turn is audited in: the N's own repository (design
    /// 1 #12). None for an N without a repository (the workspace N, a top-level spec outside any
    /// repository). Example: "n-<h>-a1b2-c3d4" in svc/a -> (/w/svc/a, its checkout).
    fn nmk_audit_target(
        &self,
        index: usize,
        actor: &str,
    ) -> Option<(PathBuf, Option<crate::spec_source::Checkout>)> {
        let node = self.nmk_requirement(index, actor)?;
        let facts = self.nmk_facts(index);
        let repo = facts.repos.by_rel(&node.repo)?;
        let workspace = &self.slots[index].data.path;
        let checkout = crate::nmk_worktree::workspace_dir(workspace)
            .map(|dir| crate::spec_source::Checkout::of(&dir, repo));
        Some((self.nmk_repo_path(index, &node.repo), checkout))
    }

    /// Record or inspect one N turn without doing filesystem work in the drain.
    pub(super) fn nmk_audit_turn(&mut self, index: usize, actor: &str, busy: bool) {
        if NmkRole::of(actor) != Some(NmkRole::N) {
            return;
        }
        let ws = &self.slots[index].data;
        let path = ws.path.clone();
        let kind = self.nmk_agent_kind(ws, actor);
        let Some(session) = ws.nmk.session(actor, kind).map(str::to_owned) else {
            return;
        };
        let Some(live) = self
            .nmk_view_mut(&path)
            .and_then(|view| view.live.get_mut(actor))
        else {
            return;
        };
        let now = chrono::Utc::now();
        if busy {
            let (send, receive) = tokio::sync::oneshot::channel();
            live.audit = Some(Turn {
                start: now,
                baseline: receive,
            });
            let Some((repo, checkout)) = self.nmk_audit_target(index, actor) else {
                // Nothing to audit: the receiver sees a closed channel and skips the turn.
                drop(send);
                return;
            };
            crate::task::spawn_on(&self.background_runtime, async move {
                let _ = send.send(nmk_audit::baseline(&repo, checkout).await);
            });
        } else if let Some(turn) = live.audit.take() {
            let tx = self.app_event_tx.clone();
            let actor = actor.to_owned();
            crate::task::spawn_on(&self.background_runtime, async move {
                if let Ok(Ok(baseline)) = turn.baseline.await
                    && let Ok(findings) =
                        nmk_audit::inspect(&path, baseline, kind, &session, turn.start, now).await
                    && !(findings.restored.is_empty() && findings.observed.is_empty())
                {
                    (tx)(RuntimeEvent::Audited(path, actor, findings));
                }
            });
        }
    }

    /// Notify the turn owner about edits gsdv could reproduce, and record unmatched paths.
    pub(super) fn nmk_audited(&mut self, path: &Path, actor: &str, findings: nmk_audit::Findings) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|ws| ws.path == path)
        else {
            return;
        };
        nmk_journal::record(
            path,
            nmk_journal::NmkEvent::Audit,
            json!({"agent": actor, "restored": findings.restored, "observed": findings.observed}),
        );
        let mut text = String::new();
        if !findings.restored.is_empty() {
            text.push_str(&format!(
                "未经 spec 命令的文档改动已撤回：{}。请通过 spec edit 写入需求。",
                findings.restored.join(", ")
            ));
        }
        if !findings.observed.is_empty() {
            let observed = findings
                .observed
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            text.push_str(&format!("\n规格目录有新增的未提交改动：{observed}。"));
            // Design 2.8: the Ms with open changes on this node or below it hear about it in
            // their next digest; they are not woken for it.
            for manager in self.nmk_managers_under(index, actor) {
                self.nmk_mention(
                    index,
                    &manager,
                    format!("{actor} 结束轮次时检测到规格目录改动：{observed}。"),
                );
            }
        }
        self.nmk_notify(index, actor, None, MailEntry::new(None, text));
    }
}
