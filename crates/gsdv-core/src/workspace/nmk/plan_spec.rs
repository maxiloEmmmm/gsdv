//! The spec a plan works from (O-54): the first dispatch of a plan records the commit of the
//! step's spec branch that gsdv had loaded (`SpecFacts::spec_heads`); the K reads the step from
//! that commit, never from the latest spec checkout. N's later edits reach the K only as an
//! amend, which starts a new plan with a new snapshot. The ledger record is the change's
//! `plan_specs`; this module derives everything else (show, assignment line, N's hint) from it.
use super::*;
use crate::nmk_model::{NmkChange, NmkRequirement, NmkSpecSnapshot};
use serde_json::{Value, json};

impl WorkspaceRuntime {
    /// The snapshot a dispatch of `change_id` would record now: the change's step document at
    /// the commit its repository's spec checkout was loaded from; None when that repository is
    /// read from its directory (no spec checkout) or the step is not projected.
    /// Example: c31 on orbit-api#cmyr/daux/mbliyd -> {commit: "3f2a…", repo: "core/orbit-api",
    /// document: "gsdv-spec/ps/cmyr.api/daux.task-fav-delete.md"}.
    pub(super) fn nmk_spec_snapshot(
        &self,
        index: usize,
        change_id: &str,
    ) -> Option<NmkSpecSnapshot> {
        let change = self.slots[index].data.nmk.changes.get(change_id)?;
        let node = self.nmk_requirement(index, change.target())?;
        let facts = self.nmk_facts(index);
        let commit = facts.spec_heads.get(&node.repo)?;
        Some(NmkSpecSnapshot {
            commit: commit.clone(),
            repo: node.repo.clone(),
            document: node.repo_document.clone(),
        })
    }

    /// Record the plan's snapshot at its first dispatch (O-54); a later dispatch of the same
    /// plan keeps the first one. Example: c31 plan 0 dispatched at spec 3f2a -> plan_specs {0: 3f2a}.
    pub(super) fn nmk_record_plan_spec(&mut self, index: usize, change_id: &str, plan: u64) {
        let Some(spec) = self.nmk_spec_snapshot(index, change_id) else {
            return;
        };
        if self.slots[index]
            .data
            .nmk
            .record_plan_spec(change_id, plan, spec)
        {
            self.mark_workspace_store_dirty();
        }
    }

    /// The shell command that prints a file of the snapshot, e.g. (snapshot, document) ->
    /// "git -C /w/core/orbit-api show 3f2a…:gsdv-spec/ps/cmyr.api/daux.task-fav-delete.md".
    fn nmk_spec_read(&self, index: usize, spec: &NmkSpecSnapshot) -> String {
        let repo = self.nmk_repo_path(index, &spec.repo);
        format!(
            "git -C {} show {}:{}",
            shell_word(&repo.display().to_string()),
            spec.commit,
            shell_word(&spec.document.display().to_string())
        )
    }

    /// `show`'s view of the spec of `plan` for a K (and anyone reading `show CHANGE`): where the
    /// step is and the commands that read it and the other spec files at that commit; Null when
    /// the plan has no snapshot (read `node.document` then). Example: c31 plan 0 -> {"plan":0,
    /// "commit":"3f2a…","document":"gsdv-spec/…","read":"git -C … show 3f2a…:gsdv-spec/…",…}.
    pub(super) fn nmk_plan_spec_json(&self, index: usize, change: &NmkChange, plan: u64) -> Value {
        let Some(spec) = change.plan_specs.get(&plan) else {
            return Value::Null;
        };
        let repo = self.nmk_repo_path(index, &spec.repo);
        json!({
            "plan": plan,
            "commit": spec.commit,
            "document": spec.document,
            "read": self.nmk_spec_read(index, spec),
            "files": format!(
                "git -C {} ls-tree -r --name-only {} gsdv-spec",
                shell_word(&repo.display().to_string()),
                spec.commit
            ),
            "rule": "This plan works from this spec commit and the amendments sent up to it. Do not read the latest spec checkout: N's later edits reach you only as an amend (a new plan).",
        })
    }

    /// The assignment's spec line (O-54): which commit the plan works from and how to read it;
    /// empty when the plan has no snapshot. Example: c31 plan 0 -> "\nSpec of plan 0: the step
    /// as of spec commit 3f2a…: `git -C … show 3f2a…:gsdv-spec/…` …".
    pub(super) fn nmk_plan_spec_line(&self, index: usize, change_id: &str, plan: u64) -> String {
        let Some(spec) = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .and_then(|change| change.plan_specs.get(&plan))
        else {
            return String::new();
        };
        format!(
            "\nSpec of plan {plan}: the step as of spec commit {}: `{}` (`gsdv nmk show {change_id}` gives the commands for the other spec files at this commit). Work from this snapshot and the amendments sent up to this plan, not from the latest spec checkout: edits N makes later reach you only as an amend, which starts a new plan.",
            spec.commit,
            self.nmk_spec_read(index, spec)
        )
    }

    /// What N is told when it edits a node whose step has a change in development (O-54): the
    /// edit does not reach the K, an amend does. None when nothing is in development there.
    /// Example: N edits step daux/mbliyd while k3 works on c31 plan 0 -> "c31 正按 plan 0 的规格
    /// 快照开发，这次改动不会到 K；…发 `gsdv nmk amend c31 TEXT`…".
    pub(super) fn nmk_spec_edit_note(&self, index: usize, node: &NmkRequirement) -> Option<String> {
        let requirements = self.nmk_requirements(index);
        let below: Vec<&str> = std::iter::once(node.id.as_str())
            .chain(
                crate::nmk_model::nmk_descendants(requirements, &node.id)
                    .into_iter()
                    .map(|n| n.id.as_str()),
            )
            .collect();
        let notes: Vec<String> = self.slots[index]
            .data
            .nmk
            .changes
            .iter()
            .filter(|(_, change)| {
                below.contains(&change.target())
                    && !change.accepted()
                    && change.landed_at.is_none()
            })
            .filter_map(|(id, change)| {
                let plan = change.plan_round();
                change.plan_specs.get(&plan)?;
                let workers = change.current_workers().join("、");
                Some(format!(
                    "{id} 正由 {workers} 按 plan {plan} 的规格快照开发，这次改动不会到 K；要 K 按它做，和用户确认后发 `gsdv nmk amend {id} TEXT`（开启新 plan，新 plan 带新快照）"
                ))
            })
            .collect();
        (!notes.is_empty()).then(|| notes.join("；"))
    }
}

/// Quote a word for a POSIX shell when it needs it. Example: "/w/a b" -> "'/w/a b'"; "/w/a" -> "/w/a".
fn shell_word(word: &str) -> String {
    if word
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "/._-+:@%".contains(ch))
    {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}
