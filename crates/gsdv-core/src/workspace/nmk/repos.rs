//! Per-repository facts the drain reads synchronously: the latest workflow load (`SpecFacts`,
//! the requirement projection) and the spec branch gsdv owns per repository. No git runs here.
use super::*;
use crate::nmk_model::NmkRequirement;

impl WorkspaceRuntime {
    /// The facts of the latest workflow load (cheap `Arc` clones), e.g. for a background job.
    pub(super) fn nmk_facts(&self, index: usize) -> SpecFacts {
        self.slots[index]
            .nmk
            .as_ref()
            .map(|view| view.facts.clone())
            .unwrap_or_default()
    }

    /// The projected nodes of the latest load, e.g. [workspace row, repo, project, …].
    pub(super) fn nmk_requirements(&self, index: usize) -> &[NmkRequirement] {
        self.slots[index]
            .nmk
            .as_ref()
            .map(|view| view.requirements.as_slice())
            .unwrap_or_default()
    }

    /// The projected node with this graph ID, e.g. "shop#p1/t1" -> that task.
    pub(super) fn nmk_node_by_spec(&self, index: usize, spec_id: &str) -> Option<&NmkRequirement> {
        self.nmk_requirements(index)
            .iter()
            .find(|node| !node.spec_id.is_empty() && node.spec_id == spec_id)
    }

    /// Absolute path of a repository given relative to the workspace, e.g. "svc/a" -> /w/svc/a;
    /// "" -> /w.
    pub(super) fn nmk_repo_path(&self, index: usize, repo: &Path) -> PathBuf {
        let root = &self.slots[index].data.path;
        if repo.as_os_str().is_empty() {
            root.clone()
        } else {
            root.join(repo)
        }
    }

    /// The spec branch of a repository, which is also its default target branch: gsdv's
    /// setting in the ledger (a `branch` just set counts before the reload), else what the
    /// latest load resolved (`origin/HEAD`); Err tells the user what to do.
    /// Example: set to release/1.0 -> Ok("release/1.0"); origin/HEAD -> origin/main -> Ok("main").
    pub(super) fn nmk_spec_branch(&self, index: usize, repo: &Path) -> Result<String, String> {
        if let Some(branch) = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.branches.repos.get(repo).cloned())
        {
            return Ok(branch);
        }
        let facts = self.nmk_facts(index);
        facts.spec_branches.get(repo).cloned().ok_or_else(|| {
            let error = crate::nmk_target::TargetError::NoDefault.to_string();
            match facts.repos.by_rel(repo) {
                Some(found) => format!("{}：{error}", found.name),
                None => error,
            }
        })
    }
}
