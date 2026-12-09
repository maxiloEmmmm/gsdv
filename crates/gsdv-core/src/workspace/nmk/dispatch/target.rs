//! Name a node in an agent command: `仓库名#id`, `仓库名`, an N's ID or a bare 6-character step
//! ID. Shared by `report` and `handoff`; nothing is guessed (2.2, 2.10).
use super::*;
use crate::data::WorkflowAgentTargetKind;

impl<D: Default> WorkspaceRuntime<D> {
    /// The N of the named node. Example: "zettos-task#a1b2/c3d4" -> "n-…-a1b2-c3d4";
    /// "zettos-build" -> its repo N; "lpsjl1" -> the N of that step when it is unique.
    pub(in crate::workspace::nmk) fn nmk_node_target(
        &self,
        index: usize,
        text: &str,
    ) -> Result<String, String> {
        let text = text.trim();
        let nodes = self.nmk_requirements(index);
        if let Some(node) = nodes.iter().find(|node| node.id == text) {
            return Ok(node.id.clone());
        }
        let facts = self.nmk_facts(index);
        if text.contains('#') {
            let at = facts
                .graph
                .resolve(&facts.repos, text)
                .map_err(|error| format!("{text}: {error}"))?;
            let spec = &facts.graph.nodes[at].id;
            return nodes
                .iter()
                .find(|node| &node.spec_id == spec)
                .map(|node| node.id.clone())
                .ok_or_else(|| format!("{text}: the node is not in the loaded workflow"));
        }
        let suffix = format!("-{text}");
        let steps: Vec<&str> = nodes
            .iter()
            .filter(|node| node.kind == WorkflowAgentTargetKind::Step && node.id.ends_with(&suffix))
            .map(|node| node.id.as_str())
            .collect();
        let repo = facts.repos.by_name(text);
        match (steps.as_slice(), repo) {
            ([_], Ok(found)) => Err(format!(
                "{text} is both a step ID and the repository {}: write {text}#… or the N's ID",
                found.rel.display()
            )),
            ([one], Err(_)) => Ok((*one).to_owned()),
            ([_, _, ..], _) => Err(format!(
                "step {text} exists in several tasks; write 仓库名#项目ID/taskID/{text} or the N's ID: {}",
                steps.join(", ")
            )),
            ([], Ok(found)) => nodes
                .iter()
                .find(|node| node.kind == WorkflowAgentTargetKind::Repo && node.repo == found.rel)
                .map(|node| node.id.clone())
                .ok_or_else(|| {
                    format!(
                        "repository {text} has no gsdv-spec yet: the workspace N writes its first root.md with `spec init {text} --file F`"
                    )
                }),
            ([], Err(crate::workspace_repos::RepoLookupError::Unknown(_))) => Err(format!(
                "no node {text}: give 仓库名#id, 仓库名, a 6-character step ID or an N's ID"
            )),
            ([], Err(error)) => Err(error.to_string()),
        }
    }
}
