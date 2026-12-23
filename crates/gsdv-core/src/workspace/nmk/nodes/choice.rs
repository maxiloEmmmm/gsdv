//! What a launch of an NMK agent uses: CLI, model, effort and provider from the settings of its NS
//! (the global ones behind them), and its recorded conversation when that CLI and provider can
//! resume it; else it starts a new one and the old one is handed over. The same resolution, on
//! settings about to be saved, tells which running agents have to restart.
use super::*;
use crate::nmk_ledger::Recorded;
use crate::nmk_model::{Effort, NmkModels, SettingRole};
use crate::nmk_view::NmkModelSettings;

/// What the settings give a role, e.g. M -> {Codex, "gpt-6.2-astra", XHigh, "frank"}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleChoice {
    /// The CLI, e.g. Codex.
    pub kind: AgentKind,
    /// Its model, e.g. "gpt-6.2-astra".
    pub model: String,
    /// Its reasoning effort, e.g. XHigh.
    pub effort: Effort,
    /// Its model provider ("" = the CLI default), e.g. "frank".
    pub provider: String,
}

impl RoleChoice {
    /// One line for the settings views. Example: {Codex, "gpt-6.2-astra", XHigh, "frank"} ->
    /// "codex · gpt-6.2-astra · xhigh · frank"; the CLI's own provider is left out.
    pub fn line(&self) -> String {
        let mut text = format!("{} · {} · {}", self.kind, self.model, self.effort);
        if !self.provider.is_empty() {
            text.push_str(" · ");
            text.push_str(&self.provider);
        }
        text
    }
}

/// What the next launch of one agent uses, e.g. m1: Codex on frank, resuming "0199…"; or Codex on
/// work, starting over from the conversation it had on frank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::workspace::nmk) struct LaunchChoice {
    /// What the settings say.
    pub(super) role: RoleChoice,
    /// The recorded session to resume; None starts a new one.
    pub(super) session: Option<String>,
    /// The recorded conversation this launch cannot resume: it is handed over to the new session.
    left: Option<Recorded>,
}

impl LaunchChoice {
    /// What changed when the launch hands the conversation over, as its agent is told; None when
    /// it resumes or has nothing to resume. Example: from Claude to Codex -> Some("claude →
    /// codex"); from the CLI default to work -> Some("默认 → work").
    pub(super) fn handover(&self) -> Option<String> {
        let name = |provider: &str| match provider {
            "" => "默认".to_owned(),
            name => name.to_owned(),
        };
        let left = self.left.as_ref()?;
        Some(if left.at.cli == self.role.kind {
            let made = left.provider.as_deref().unwrap_or_default();
            format!("{} → {}", name(made), name(&self.role.provider))
        } else {
            format!("{} → {}", left.at.cli, self.role.kind)
        })
    }
}

/// A running agent whose process does not match given settings, e.g. {"m1", fresh: true}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::workspace::nmk) struct Outdated {
    /// Agent ID, e.g. "m1".
    pub(in crate::workspace::nmk) id: String,
    /// Its next launch cannot resume its conversation.
    pub(in crate::workspace::nmk) fresh: bool,
}

impl WorkspaceRuntime {
    /// What the saved settings give a role in NS `ns` of workspace `ws`: CLI, then model, effort
    /// and provider for that CLI. Example: (ws, "main", M) with M on Claude -> {Claude,
    /// "claude-opus-5-5", High, ""}.
    pub fn nmk_role_choice(
        &self,
        ws: &WorkspaceViewData,
        ns: &str,
        role: SettingRole,
    ) -> RoleChoice {
        self.nmk_role_choice_in(ws, ws.nmk_settings.ns.get(ns), &self.nmk_defaults, role)
    }

    /// What a role gets from its NS's set `own` and the global one behind it. Example: own {m:
    /// {}}, global {m: Codex on frank} -> {Codex, "gpt-6.2-astra", XHigh, "frank"}.
    fn nmk_role_choice_in(
        &self,
        ws: &WorkspaceViewData,
        own: Option<&NmkModels>,
        global: &NmkModels,
        role: SettingRole,
    ) -> RoleChoice {
        let own = own.unwrap_or(global);
        let kind = own.agent(role, global).unwrap_or(ws.agent_kind);
        RoleChoice {
            kind,
            model: own.model(role, kind, global).to_owned(),
            effort: own.effort(role, kind, global),
            provider: own
                .provider(role, kind, global)
                .map(str::to_owned)
                .or_else(|| self.nmk_workspace_provider(ws, kind))
                .unwrap_or_default(),
        }
    }

    /// What a launch of agent `id` uses under `settings`; None for an unknown agent. Example: (0,
    /// "n1", the saved ones) with a Codex session made on frank and still on frank -> {role: …,
    /// session: Some("0199…")}.
    pub(super) fn nmk_launch_choice(
        &self,
        index: usize,
        id: &str,
        settings: &NmkModelSettings,
    ) -> Option<LaunchChoice> {
        let ws = &self.slots[index].data;
        let agent = ws.nmk_ledger.get().ok()?.agents.get(id)?;
        let own = settings.ns.get(&agent.ns);
        let role = self.nmk_role_choice_in(ws, own, &settings.global, agent.role.into());
        let (session, left) = match agent.recorded(role.kind) {
            Some(made) if made.resumes_on(role.kind, &role.provider) => {
                (Some(made.at.session), None)
            }
            left => (None, left),
        };
        Some(LaunchChoice {
            role,
            session,
            left,
        })
    }

    /// The running agents of the workspace at `index` whose process is not what a launch under
    /// `settings` would start. Example: M's model changed while m1 runs -> [{m1, fresh: false}];
    /// its Codex provider -> [{m1, fresh: true}]; nothing changed -> [].
    pub(in crate::workspace::nmk) fn nmk_outdated(
        &self,
        index: usize,
        settings: &NmkModelSettings,
    ) -> Vec<Outdated> {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return Vec::new();
        };
        view.live
            .iter()
            .filter(|(id, _)| view.running(id))
            .filter_map(|(id, live)| {
                let next = self.nmk_launch_choice(index, id, settings)?;
                let same = next.role.kind == live.kind
                    && next.role.model == live.model
                    && next.role.effort == live.effort
                    && next.role.provider == live.provider;
                (!same).then(|| Outdated {
                    id: id.clone(),
                    fresh: next.left.is_some(),
                })
            })
            .collect()
    }
}
