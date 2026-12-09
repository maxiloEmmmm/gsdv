//! Per-repository facts the drain reads synchronously (NMK multi-repo 2.4): which repository a
//! node lives in, its default (spec) branch and a change's target branch, from the latest
//! workflow load (`SpecFacts`) and the ledger. No git runs here.
use super::*;
use crate::nmk_model::{LaneKey, NmkRequirement};

impl<D: Default> WorkspaceRuntime<D> {
    /// The facts of the latest workflow load (cheap `Arc` clones), e.g. for a background job.
    pub(super) fn nmk_facts(&self, index: usize) -> SpecFacts {
        self.nmk_view(&self.slots[index].data.path)
            .map(|view| view.facts.clone())
            .unwrap_or_default()
    }

    /// Absolute path of a repository given relative to the workspace, e.g. "svc/a" -> /w/svc/a.
    pub(super) fn nmk_repo_path(&self, index: usize, repo: &Path) -> PathBuf {
        let root = &self.slots[index].data.path;
        if repo.as_os_str().is_empty() {
            root.clone()
        } else {
            root.join(repo)
        }
    }

    /// The projected node with this ID, e.g. "n-root-a1b2-c3d4-k3f9aa" -> its step.
    pub(super) fn nmk_requirement(&self, index: usize, id: &str) -> Option<&NmkRequirement> {
        self.nmk_requirements(index)
            .iter()
            .find(|node| node.id == id)
    }

    /// Default branch of a repository, which is also its spec branch (G2=c+a): root.md
    /// `目标分支：` > the migrated old trunk > `origin/HEAD`; Err tells the user what to do.
    /// Example: legacy {"": "main"} -> Ok("main") for the workspace's own repo.
    pub(super) fn nmk_spec_branch(&self, index: usize, repo: &Path) -> Result<String, String> {
        let facts = self.nmk_facts(index);
        let state = &self.slots[index].data.nmk;
        crate::nmk_target::pick_default(
            facts.graph.repo_branches.get(repo).map(String::as_str),
            state.legacy_trunks.get(repo).map(String::as_str),
            facts.origin_heads.get(repo).map(String::as_str),
        )
        .map_err(|error| error.to_string())
    }

    /// Lane a node's work lands in: its repository and target branch (step `目标分支：` > the
    /// repository default). Example: step with `目标分支：release/3.2` -> (svc/a, release/3.2).
    pub(super) fn nmk_node_lane(
        &self,
        index: usize,
        node: &NmkRequirement,
    ) -> Result<LaneKey, String> {
        let facts = self.nmk_facts(index);
        let declared = facts
            .graph
            .find(&node.spec_id)
            .and_then(|at| facts.graph.nodes[at].target_branch.clone());
        let branch = match declared {
            Some(branch) => branch,
            None => self.nmk_spec_branch(index, &node.repo)?,
        };
        Ok(LaneKey::new(node.repo.clone(), branch))
    }
}
