//! The role prompt of an NMK node (O-31): one builder for the developer instructions a launch
//! passes and for what `gsdv nmk rules` prints, so a resumed session reads the same text a new
//! one starts with.
use super::workspace_n;
use crate::nmk_model::NmkRole;
use crate::workspace::nmk::WorkspaceRuntime;
use std::collections::BTreeMap;

/// The one digest item a resumed session gets when the role rules changed since it started
/// (O-31): the rules themselves are fetched with `gsdv nmk rules`, so the conversation the user
/// reads carries only this line.
pub(super) const RULES_UPDATED: &str = "[NMK 规则已更新] 先运行 \"${GSDV_BIN:-gsdv}\" nmk rules 读现行规则（和你记得的冲突时以它为准），再处理下面的事项。";

/// A node's role prompt and the hash of its rules part.
pub(in crate::workspace::nmk) struct RolePrompt {
    /// Full developer instructions, e.g. "Your gsdv NMK role is k. Node ID: k1. …".
    pub text: String,
    /// xxh3 of the rules part only (not the node's ID, scope or repository list): a change of
    /// it means the gsdv release changed how this role works.
    pub rules_hash: u64,
}

/// A skill file without its YAML front matter, e.g. "---\nname: x\n---\n\nBody" -> "Body".
fn skill_body(text: &str) -> &str {
    text.strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(text, |(_, body)| body.trim_start())
}

impl WorkspaceRuntime {
    /// Role and scope of a node: an N's document path, an M's or K's label; None for an
    /// unknown ID. Example: "k1" labelled "K1" -> Some((K, "K1")); "n-…-a1b2" -> Some((N,
    /// "Root / Search")).
    pub(in crate::workspace::nmk) fn nmk_role_scope(
        &self,
        index: usize,
        id: &str,
    ) -> Option<(NmkRole, String)> {
        let state = &self.slots[index].data.nmk;
        if let Some(n) = self.nmk_requirements(index).iter().find(|n| n.id == id) {
            Some((NmkRole::N, n.path.clone()))
        } else if let Some(label) = state.managers.get(id) {
            Some((NmkRole::M, label.clone()))
        } else {
            state
                .workers
                .get(id)
                .map(|worker| (NmkRole::K, worker.label.clone()))
        }
    }

    /// The role prompt node `id` launches with: the shared gsdv-wf-view protocol plus only
    /// this role's rules (progressive disclosure); an N also gets who it is, the documents it
    /// owns, the repository list and the running gsdv's gsdv-wf.
    /// Example: (k1, K, "K1") -> "Your gsdv NMK role is k. Node ID: k1. Scope: K1.\n…k.md…".
    pub(in crate::workspace::nmk) fn nmk_role_prompt(
        &self,
        index: usize,
        id: &str,
        role: NmkRole,
        scope: &str,
    ) -> RolePrompt {
        let role_rules = role.rules();
        let context = if role == NmkRole::N {
            self.nmk_n_context(index, id)
        } else {
            String::new()
        };
        // An N writes documents: it gets the running gsdv's gsdv-wf too, so an older copy
        // installed in the provider's global skills (or none, with an isolated store) does
        // not decide the document format. M and K follow the documents N wrote.
        let document_rules = if role == NmkRole::N {
            format!(
                "\n\nThe running gsdv also supplied the current gsdv-wf skill (how project, task and step documents are written) below. It supersedes any installed gsdv-wf copy.\n{}",
                skill_body(include_str!(
                    "../../../../../../assets/skills/gsdv-wf/SKILL.md"
                ))
            )
        } else {
            String::new()
        };
        let shared_rules = include_str!("../../../../../../assets/skills/gsdv-wf-view/SKILL.md");
        let text = format!(
            "Your gsdv NMK role is {}. Node ID: {id}. Scope: {scope}.\nThe running gsdv supplied the current gsdv-wf-view instructions below. Follow them directly. Run gsdv commands through \"${{GSDV_BIN:-gsdv}}\" nmk ... so they address this workspace.\n{shared_rules}\n\n{context}{role_rules}{document_rules}",
            role.as_str(),
        );
        let rules_hash = xxhash_rust::xxh3::xxh3_64(
            format!("{shared_rules}\n{role_rules}\n{document_rules}").as_bytes(),
        );
        RolePrompt { text, rules_hash }
    }

    /// What an N is told about itself: the workspace N owns the documents without an intent;
    /// an intent's N owns every document of its intent. Example: "n-i-dark-mode" -> "You are
    /// the N of intent dark-mode…\n你的文档…- shop / 导出 / 按钮 · shop#p1/t1/a1b2c3\n…".
    fn nmk_n_context(&self, index: usize, id: &str) -> String {
        use crate::data::WorkflowAgentTargetKind as Kind;
        let who = match crate::nmk_model::n_intent(id) {
            Some(intent) => format!(
                "You are the N of intent {intent} (ID {id}): every document of this intent, in every repository, is yours to write; you pair with its M, and the user talks to you about it."
            ),
            None => format!(
                "You are the workspace N (ID {id}): the documents without an intent are yours. Agree an intent ID with the user and write `意图：<id>`; from then on that intent's N owns them (gsdv starts it with a summary)."
            ),
        };
        let requirements = self.nmk_requirements(index);
        let owned: Vec<&crate::nmk_model::NmkRequirement> = requirements
            .iter()
            .filter(|node| {
                matches!(
                    node.kind,
                    Kind::Repo | Kind::Project | Kind::Task | Kind::Step
                )
            })
            .filter(|node| self.nmk_owner(index, node) == id)
            .collect();
        let view = self.nmk_view(&self.slots[index].data.path);
        workspace_n::context(
            &who,
            &owned,
            requirements,
            view.map(|view| view.facts.repos.as_ref()),
            view.map(|view| view.facts.spec_branches.as_ref())
                .unwrap_or(&BTreeMap::new()),
        )
    }

    /// `gsdv nmk rules`: the caller's current role prompt, the same text a new session of it
    /// would launch with. Example: k1 -> {"rules": "Your gsdv NMK role is k. Node ID: k1. …"}.
    pub(in crate::workspace::nmk) fn nmk_rules(
        &self,
        index: usize,
        actor: &str,
    ) -> Result<serde_json::Value, String> {
        let (role, scope) = self
            .nmk_role_scope(index, actor)
            .ok_or("The calling agent is no longer registered in this workspace")?;
        let prompt = self.nmk_role_prompt(index, actor, role, &scope);
        Ok(serde_json::json!({"rules": prompt.text}))
    }
}
