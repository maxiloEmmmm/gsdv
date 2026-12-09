//! `gsdv nmk notify`: a repo, project or task N tells the Ns below it and the Ns of its direct
//! parts that its documents changed. Only Ns with a running process hear it; the others read
//! the latest documents when they start.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::nmk_descendants;
use serde_json::json;

impl<D: Default> WorkspaceRuntime<D> {
    /// Queue "[文档变更 from N] TEXT" for every running descendant N and running direct-part N,
    /// e.g. task N -> its running step Ns and the N of a part in another repo; returns
    /// {"notified": [...]}. A step's N has nothing below it.
    pub(in crate::workspace::nmk) fn nmk_notify_descendants(
        &mut self,
        index: usize,
        actor: &str,
        text: &str,
    ) -> Reply {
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
        let text = text.trim();
        if text.is_empty() {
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
}
