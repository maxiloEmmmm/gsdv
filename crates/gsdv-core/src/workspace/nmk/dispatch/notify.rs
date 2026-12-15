//! `gsdv nmk notify`: a repo, project or task N tells the Ns below it and the Ns of its direct
//! parts that its documents changed. Only Ns with a running process hear it; the others read
//! the latest documents when they start.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::nmk_descendants;
use serde_json::json;

impl WorkspaceRuntime {
    /// Queue "[文档变更 from N] TEXT" for every running descendant N and running direct-part N,
    /// e.g. task N -> its running step Ns and the N of a part in another repo; returns
    /// {"notified": [...]}. A step's N has nothing below it. `to` (`--to`, O-56) narrows it to
    /// the named nodes and the Ns on the way down to them, e.g. project cmyr `--to ea1429` ->
    /// task bftc and step ea1429, not the unrelated running tags task N.
    pub(in crate::workspace::nmk) fn nmk_notify_descendants(
        &mut self,
        index: usize,
        actor: &str,
        text: &str,
        to: &[String],
    ) -> Reply {
        let text = text.trim();
        let targets = self.nmk_notify_targets(index, actor, text, to)?;
        let (notified, idle): (Vec<String>, Vec<String>) = targets
            .into_iter()
            .partition(|id| self.nmk_host_running(index, id));
        for id in &notified {
            self.nmk_notify(
                index,
                id,
                Some(actor),
                MailEntry::new(None, format!("[文档变更 from {actor}] {text}")),
            );
        }
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Notify,
            json!({"agent": actor, "notified": notified, "not_running": idle, "text": text}),
        );
        Ok(json!({"notified": notified}))
    }

    /// The Ns a notify of `actor` reaches (running or not), with every check of the command:
    /// a repo, project or task N, a non-empty text, `to` nodes it reaches. Also the check of
    /// an unattended N's notify draft. Example: task N, to [] -> its step Ns and part Ns; a
    /// step N -> Err.
    pub(in crate::workspace::nmk) fn nmk_notify_targets(
        &self,
        index: usize,
        actor: &str,
        text: &str,
        to: &[String],
    ) -> Result<Vec<String>, String> {
        let requirements = self.nmk_requirements(index);
        let source = requirements
            .iter()
            .find(|n| n.id == actor)
            .ok_or("only a requirement agent may notify")?;
        if source.kind == WorkflowAgentTargetKind::Step {
            return Err(
                "A step's N has no Ns below it; notify is for repo, project and task Ns".into(),
            );
        }
        if text.trim().is_empty() {
            return Err("notify needs the change in the documents".into());
        }
        // The Ns below it, plus the Ns of its direct parts (2.7): a coordination document's
        // contract changed; whether to pass it further down is theirs to judge.
        let mut targets: Vec<String> = nmk_descendants(requirements, actor)
            .into_iter()
            .map(|n| n.id.clone())
            .collect();
        for part in self.nmk_parts(index, actor) {
            if let Some(n) = part.n
                && n != actor
                && !targets.contains(&n)
            {
                targets.push(n);
            }
        }
        if !to.is_empty() {
            targets = self.nmk_notify_chain(index, &targets, to)?;
        }
        Ok(targets)
    }

    /// Narrow `targets` (the Ns notify reaches) to the nodes `to` names and the Ns of `targets`
    /// above each of them (the chain down from the notifier), in `targets` order. A node that
    /// notify does not reach is refused with what it does reach.
    /// Example: targets [bftc, qtqw, ea1429, …], to ["orbit-api#ea1429"] -> [bftc, ea1429].
    fn nmk_notify_chain(
        &self,
        index: usize,
        targets: &[String],
        to: &[String],
    ) -> Result<Vec<String>, String> {
        let requirements = self.nmk_requirements(index);
        let mut keep = std::collections::BTreeSet::new();
        for name in to {
            let id = self.nmk_node_target(index, name)?;
            if !targets.contains(&id) {
                return Err(format!(
                    "{name} is neither below you nor one of your parts; notify reaches: {}",
                    targets.join(", ")
                ));
            }
            // The node and its ancestors that notify reaches too (task between project and step).
            let mut at = Some(id);
            while let Some(id) = at {
                at = requirements
                    .iter()
                    .find(|node| node.id == id)
                    .and_then(|node| node.parent.clone());
                if targets.contains(&id) {
                    keep.insert(id);
                }
            }
        }
        Ok(targets
            .iter()
            .filter(|id| keep.contains(*id))
            .cloned()
            .collect())
    }
}
