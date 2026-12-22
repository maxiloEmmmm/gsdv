//! What a launch of an NMK agent uses: CLI, model and effort from the settings of its NS (the
//! global ones behind them), and the provider. A recorded session keeps the provider it was made
//! on, whatever the settings say now. The same resolution tells the views which running agents
//! still run with older settings.
use super::*;
use crate::nmk_model::{Effort, SettingRole};
use crate::nmk_view::SettingsDue;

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

/// What the next launch of one agent uses, e.g. n1: the settings' choice, resuming "0199…" on
/// "frank" although the settings now say "work".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::workspace::nmk) struct LaunchChoice {
    /// What the settings say.
    pub(super) role: RoleChoice,
    /// The recorded session of that CLI to resume; None starts a new one.
    pub(super) session: Option<String>,
    /// The provider it runs on: the resumed session's own, else the settings', e.g. "frank".
    pub(super) provider: String,
    /// The CLI of a recorded session this launch does not resume because the settings chose
    /// another CLI, e.g. Some(Codex) for a role switched to Claude.
    left: Option<AgentKind>,
}

impl LaunchChoice {
    /// What the user should know when the launch does not match the recorded session. Example:
    /// n1's Codex session made on frank, the settings say work -> "n1 resumes its codex session
    /// on provider frank, …"; nothing recorded, or both agree -> None.
    pub(super) fn note(&self, id: &str) -> Option<String> {
        let name = |provider: &str| match provider {
            "" => "the CLI default".to_owned(),
            name => name.to_owned(),
        };
        let kind = self.role.kind;
        if self.provider != self.role.provider {
            return Some(format!(
                "{id} resumes its {kind} session on provider {}, where it was made; the settings say {} (New session switches)",
                name(&self.provider),
                name(&self.role.provider),
            ));
        }
        self.left.map(|left| {
            format!("{id} starts a new {kind} session, as the settings say; its {left} session is not resumed")
        })
    }
}

impl WorkspaceRuntime {
    /// What the settings give a role in NS `ns` of workspace `ws`: CLI, then model, effort and
    /// provider for that CLI. Example: (ws, "main", M) with M on Claude -> {Claude,
    /// "claude-opus-5-5", High, ""}.
    pub fn nmk_role_choice(
        &self,
        ws: &WorkspaceViewData,
        ns: &str,
        role: SettingRole,
    ) -> RoleChoice {
        let global = &self.nmk_defaults;
        let own = ws.nmk_settings.ns.get(ns).unwrap_or(global);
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

    /// What the next launch of agent `id` uses; None for an unknown agent. Example: (0, "n1")
    /// with a Codex session made on frank -> {role: …, session: Some("0199…"), provider:
    /// "frank"}.
    pub(super) fn nmk_launch_choice(&self, index: usize, id: &str) -> Option<LaunchChoice> {
        let ws = &self.slots[index].data;
        let agent = ws.nmk_ledger.get().ok()?.agents.get(id)?;
        let role = self.nmk_role_choice(ws, &agent.ns, agent.role.into());
        let session = agent.sessions.get(&role.kind).cloned();
        let provider = session
            .as_ref()
            .and_then(|_| agent.session_providers.get(&role.kind).cloned())
            .unwrap_or_else(|| role.provider.clone());
        let left = match session {
            Some(_) => None,
            None => agent.sessions.keys().next().copied(),
        };
        Some(LaunchChoice {
            role,
            session,
            provider,
            left,
        })
    }

    /// The running agents whose process does not match the settings, and what brings them in
    /// line. Example: M's model changed while m1 runs -> {"m1": Restart}; only N's Codex
    /// provider changed and n1 has a session -> {"n1": NewSession}.
    pub(in crate::workspace::nmk) fn nmk_settings_due(
        &self,
        index: usize,
    ) -> BTreeMap<String, SettingsDue> {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return BTreeMap::new();
        };
        view.live
            .iter()
            .filter(|(id, _)| view.running(id))
            .filter_map(|(id, live)| {
                let next = self.nmk_launch_choice(index, id)?;
                let same = next.role.kind == live.kind
                    && next.role.model == live.model
                    && next.role.effort == live.effort
                    && next.provider == live.provider;
                let due = if !same {
                    SettingsDue::Restart
                } else if next.provider != next.role.provider {
                    SettingsDue::NewSession
                } else {
                    return None;
                };
                Some((id.clone(), due))
            })
            .collect()
    }
}
