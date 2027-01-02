//! Per-repository facts the drain reads synchronously: which repository a change's node lives
//! in, its spec branch and the change's target branch, from the latest workflow load
//! (`SpecFacts`) and the ledger. No git runs here.
use super::*;
use crate::nmk_ledger::{Change, LaneKey};
use crate::nmk_model::NmkRequirement;

impl WorkspaceRuntime {
    /// The facts of the latest workflow load (cheap `Arc` clones), e.g. for a background job.
    pub(super) fn nmk_facts(&self, index: usize) -> SpecFacts {
        self.nmk_view(&self.slots[index].data.path)
            .map(|view| view.facts.clone())
            .unwrap_or_default()
    }

    /// Whether the verification and landing line may touch git: the NMK engine passed its git
    /// check and the first workflow load named repositories and branches.
    /// Example: right after start, before the first load -> false.
    pub(super) fn nmk_line_ready(&self, index: usize) -> bool {
        self.slots[index].nmk.as_ref().is_some_and(|view| {
            view.engine() == crate::workspace::nmk_entry::EngineStage::Ready && view.facts.loaded
        })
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

    /// Directory name of a repository in gsdv-owned folders, e.g. svc/a -> "a-1f2e3d4c".
    pub(super) fn nmk_repo_key(&self, index: usize, repo: &Path) -> String {
        let name = self
            .nmk_repo_path(index, repo)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        crate::workspace_repos::repo_key(&name, repo)
    }

    /// The projected node with this graph ID, e.g. "shop#p1/t1/a1b2c3" -> its step row.
    pub(super) fn nmk_spec_node(&self, index: usize, spec_id: &str) -> Option<&NmkRequirement> {
        self.slots[index]
            .nmk
            .as_ref()?
            .requirements
            .iter()
            .find(|node| node.spec_id == spec_id && !spec_id.is_empty())
    }

    /// Repository a change works in: its node's, else the lane its branch was cut from.
    /// Example: c18 on a step of svc/b -> Some("svc/b"); a node gone and no lane -> None.
    pub(super) fn nmk_change_repo(&self, index: usize, change: &Change) -> Option<PathBuf> {
        self.nmk_spec_node(index, &change.node)
            .map(|node| node.repo.clone())
            .or_else(|| change.base.as_ref().map(|base| base.repo.clone()))
    }

    /// Branch of a repository, with its documents and its code: gsdv's setting, else the older line in
    /// its root.md the latest workflow load found. Example: set to main -> Ok("main"); nothing set ->
    /// Err("shop：还没定分支 …"), whatever its remote's default branch is.
    pub(super) fn nmk_spec_branch(&self, index: usize, repo: &Path) -> Result<String, String> {
        if let Some(branch) = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.branches.repos.get(repo))
        {
            return Ok(branch.clone());
        }
        let facts = self.nmk_facts(index);
        facts.spec_branches.get(repo).cloned().ok_or_else(|| {
            let error = crate::nmk_target::TargetError::Unset.to_string();
            match facts.repos.by_rel(repo) {
                Some(found) => format!("{}：{error}", found.name),
                None => error,
            }
        })
    }

    /// Lane a node's work lands in: its repository and target branch (the step's own setting
    /// in gsdv > the repository's). Example: step set to release/3.2 -> (svc/a, release/3.2); a
    /// repository without a branch -> Err, also for such a step: its documents have no place.
    pub(super) fn nmk_node_lane(
        &self,
        index: usize,
        node: &NmkRequirement,
    ) -> Result<LaneKey, String> {
        let own = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.branches.steps.get(&node.spec_id).cloned());
        let branch = self.nmk_spec_branch(index, &node.repo)?;
        Ok(LaneKey::new(node.repo.clone(), own.unwrap_or(branch)))
    }

    /// The standing `## 测试环境` lines that hold for a node: its own, then its parents', a
    /// narrower key winning. Example: step 测试机：lab2 under project 测试机：lab1 -> ["- 测试机：lab2"].
    pub(super) fn nmk_env_lines(&self, index: usize, spec_id: &str) -> Vec<String> {
        let facts = self.nmk_facts(index);
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return Vec::new();
        };
        let mut chain = Vec::new();
        let mut at = view
            .requirements
            .iter()
            .find(|node| node.spec_id == spec_id);
        // Bounded: a malformed projection cannot loop.
        for _ in 0..16 {
            let Some(node) = at else {
                break;
            };
            let standing = if node.kind == crate::data::WorkflowAgentTargetKind::Repo {
                facts.graph.repo_standing.get(&node.repo).cloned()
            } else {
                facts
                    .graph
                    .find(&node.spec_id)
                    .map(|found| facts.graph.nodes[found].standing.clone())
            };
            chain.push(standing.unwrap_or_default());
            at = node
                .parent
                .as_deref()
                .and_then(|parent| view.requirements.iter().find(|row| row.id == parent));
        }
        crate::nmk_fact::Standing::effective(&chain).env
    }
}
