//! The file with an agent's role prompt, `<nmk dir>/prompts/<agent>.md`, and its one writer: at
//! every launch, and while the agent runs whenever its text changed (the document an N is for was
//! renamed, moved, or stands under others). An agent gets one line naming it
//! ([`super::role_prompt::line`]) and reads it again after its conversation was compacted, so it
//! stays as long as the agent, which is as long as the ledger.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// The number of the next file to write: what was asked for later wins, whatever task runs first.
static NEXT: AtomicU64 = AtomicU64::new(1);
/// The newest number written per file; held while writing, so there is one writer at a time.
static WRITTEN: tokio::sync::Mutex<BTreeMap<PathBuf, u64>> =
    tokio::sync::Mutex::const_new(BTreeMap::new());

/// A role file to write, e.g. /…/nmk/3f2a/prompts/n3.md with "你是 gsdv NMK 的 N：…".
pub(super) struct RoleFile {
    /// Where it goes.
    pub path: PathBuf,
    /// Its text.
    pub text: String,
    /// Its place among all that were asked for.
    turn: u64,
}

impl RoleFile {
    /// The file of agent `id` under the workspace's NMK folder. Example: (/…/nmk/3f2a, "n3", "…")
    /// -> prompts/n3.md.
    pub(super) fn new(dir: &Path, id: &str, text: String) -> Self {
        Self {
            path: dir.join("prompts").join(format!("{id}.md")),
            text,
            turn: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// Write it unless it holds this text already or a newer one was asked for. Example: the same
    /// document -> not touched; a full disk -> Err.
    pub(super) async fn write(&self) -> std::io::Result<()> {
        let mut written = WRITTEN.lock().await;
        if written
            .get(&self.path)
            .is_some_and(|turn| *turn > self.turn)
        {
            return Ok(());
        }
        let same = tokio::fs::read(&self.path).await;
        if !same.is_ok_and(|bytes| bytes == self.text.as_bytes()) {
            if let Some(folder) = self.path.parent() {
                tokio::fs::create_dir_all(folder).await?;
            }
            tokio::fs::write(&self.path, &self.text).await?;
        }
        written.insert(self.path.clone(), self.turn);
        Ok(())
    }
}

impl WorkspaceRuntime {
    /// The role text of agent `id` as the ledger and the loaded documents have it now
    /// ([`role_prompt::text`]); None for an agent the ledger does not have.
    pub(super) fn nmk_role_text(&self, index: usize, id: &str) -> Option<String> {
        let slot = &self.slots[index];
        let ledger = slot.data.nmk_ledger.get().ok()?;
        let agent = ledger.agents.get(id)?;
        let about = agent.node.as_deref().map(|node| {
            let documents = slot.nmk.as_ref().map(|view| view.requirements.as_slice());
            role_prompt::about(node, documents.unwrap_or_default(), &slot.data.path)
        });
        Some(role_prompt::text(agent.role, about.as_deref()))
    }

    /// Write the role files of running agents whose text changed since it was written last. Runs
    /// after each load and each change of the ledger. Example: task 「导出」 of the running n3 got
    /// another title -> prompts/n3.md names it.
    pub(in crate::workspace::nmk) fn nmk_follow_roles(&mut self, index: usize) {
        let slot = &self.slots[index];
        let Some(view) = slot.nmk.as_ref() else {
            return;
        };
        let now = (view.loads, slot.data.nmk_ledger.rev());
        if view.roles_at == Some(now) {
            return;
        }
        let changed: Vec<(String, String)> = view
            .live
            .iter()
            .filter_map(|(id, live)| {
                let text = self.nmk_role_text(index, id)?;
                (text != live.role_text).then(|| (id.clone(), text))
            })
            .collect();
        let dir = crate::nmk_worktree::workspace_dir(&slot.data.path);
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        view.roles_at = Some(now);
        for (id, text) in changed {
            if let Some(live) = view.live.get_mut(&id) {
                live.role_text = text.clone();
            }
            let Some(dir) = &dir else {
                continue;
            };
            let file = RoleFile::new(dir, &id, text);
            crate::task::spawn_on(&self.background_runtime, async move {
                if let Err(error) = file.write().await {
                    log::warn!("role file {}: {error}", file.path.display());
                }
            });
        }
    }
}
