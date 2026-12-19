//! Per-repository facts the drain reads synchronously (NMK multi-repo 2.4): which repository a
//! node lives in, its default (spec) branch and a change's target branch, from the latest
//! workflow load (`SpecFacts`) and the ledger. No git runs here.
use super::*;
use crate::nmk_model::{LaneKey, NmkChange, NmkRequirement};

impl WorkspaceRuntime {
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

    /// Whether requirement node `id` is one of the parts `specs` (spec IDs) or below one,
    /// walking up its parents. Example: step zettos-build#c77e01 under part zettos-build#a1b2
    /// with {"zettos-build#a1b2"} -> true; an unrelated step -> false.
    pub(super) fn nmk_within_parts(&self, index: usize, id: &str, specs: &BTreeSet<&str>) -> bool {
        let mut at = self.nmk_requirement(index, id);
        // Bounded: a malformed projection cannot loop.
        for _ in 0..16 {
            let Some(current) = at else {
                return false;
            };
            if specs.contains(current.spec_id.as_str()) {
                return true;
            }
            at = current
                .parent
                .as_deref()
                .and_then(|parent| self.nmk_requirement(index, parent));
        }
        false
    }

    /// Repository a change works in, fixed when it is created: its node's. The node ID embeds
    /// its repository (`n-<hash of the repo path>-…`), and a lane is cut from that node, so the
    /// lane's repository (`base`) is only a copy; it answers alone once the node left the
    /// workflow. None when neither is known: the change never got a worktree, so NMK made no
    /// branch of it in any repository. Example: c18 queued on a step of svc/b -> Some("svc/b").
    pub(super) fn nmk_change_repo<'a>(
        &'a self,
        index: usize,
        change: &'a NmkChange,
    ) -> Option<&'a Path> {
        self.nmk_requirement(index, change.target())
            .map(|node| node.repo.as_path())
            .or_else(|| change.base.as_ref().map(|base| base.repo.as_path()))
    }

    /// (change, worker, branch) of every in-flight branch in one repository: open changes and
    /// accepted ones not yet landed. Changes of one intent share a branch name in every
    /// repository (2.9), so only a change's own repository counts; one whose repository is
    /// unknown made no branch anywhere and is left out.
    /// Example: svc/a with c16 (k2) open, c18 of svc/b -> [("c16", "k2", "nmk/main-x")].
    pub(super) fn nmk_repo_branches(&self, index: usize, repo: &Path) -> Vec<(&str, &str, &str)> {
        let state = &self.slots[index].data.nmk;
        state
            .changes
            .iter()
            .filter(|(id, change)| change.open() || state.landing(id))
            .filter(|(_, change)| self.nmk_change_repo(index, change) == Some(repo))
            .flat_map(|(id, change)| {
                change
                    .branches
                    .iter()
                    .map(move |(worker, branch)| (id.as_str(), worker.as_str(), branch.as_str()))
            })
            .collect()
    }

    /// Default branch of a repository, which is also its spec branch (G2=c+a): gsdv's setting
    /// (read here, so a `branch` just set counts before the reload), else what the latest
    /// workflow load resolved (`origin/HEAD`); Err tells the user what to do.
    /// Example: set to release/1.0 -> Ok("release/1.0"); origin/HEAD -> origin/main -> Ok("main").
    pub(super) fn nmk_spec_branch(&self, index: usize, repo: &Path) -> Result<String, String> {
        if let Some(branch) = self.slots[index].data.nmk.branches.repos.get(repo) {
            return Ok(branch.clone());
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

    /// Lane a node's work lands in: its repository and target branch (the step's own setting
    /// in gsdv > the repository default). Example: step set to release/3.2 -> (svc/a,
    /// release/3.2).
    pub(super) fn nmk_node_lane(
        &self,
        index: usize,
        node: &NmkRequirement,
    ) -> Result<LaneKey, String> {
        let own = self.slots[index]
            .data
            .nmk
            .branches
            .steps
            .get(&node.spec_id)
            .cloned();
        let branch = match own {
            Some(branch) => branch,
            None => self.nmk_spec_branch(index, &node.repo)?,
        };
        Ok(LaneKey::new(node.repo.clone(), branch))
    }
}
