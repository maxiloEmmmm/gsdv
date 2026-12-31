//! The NMK role settings in the TUI: a menu of what applies now (per NS the main dialogue / N and
//! M, and the global set behind them) and one form per entry, with Codex and Claude in sections
//! of their own. Saving is [`NmkAction::SaveSettings`]; when it restarts running agents,
//! [`question`] asks first.
use super::*;
use gsdv_core::nmk_model::{Effort, NmkModels, SettingRole};
use gsdv_core::nmk_view::{NmkAction, NmkView};

/// What one form edits, e.g. {ns: Some("main"), role: M}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Scope {
    /// The NS; None for the global set.
    ns: Option<String>,
    /// Whose settings.
    role: SettingRole,
}

/// The settings menu of the workspace at `index`. Example: ["Main" ▸ ["Main dialogue / N: codex ·
/// …", "M: claude · …"], "Global defaults" ▸ …].
pub(super) fn menu(app: &WorkspaceApp, index: usize, model: &NmkView) -> Vec<MenuItem> {
    let language = app.ctl.app_language;
    let runtime = &app.ctl.workspace;
    let ws = &runtime.slots[index].data;
    let entry = |label: String, ns: Option<&str>, role: SettingRole| MenuItem {
        label,
        action: Some(MenuAction::Form(form(app, index, model, ns, role))),
    };
    let mut items: Vec<MenuItem> = model
        .ns
        .iter()
        .map(|ns| {
            let roles = SettingRole::ALL.map(|role| {
                let choice = runtime.nmk_role_choice(ws, &ns.id, role);
                let name = i18n::text(language, role.title());
                entry(format!("{name}: {}", choice.line()), Some(&ns.id), role)
            });
            menu_submenu(&ns.label, quick_icons::SETTINGS, roles.into())
        })
        .collect();
    items.push(menu_separator());
    let global = SettingRole::ALL
        .map(|role| entry(i18n::text(language, role.title()).to_owned(), None, role));
    items.push(menu_submenu(
        i18n::text(language, "Global defaults"),
        quick_icons::SETTINGS,
        global.into(),
    ));
    items
}

/// A Choice whose first option inherits `below`. Example: ("CLI", ["Codex", "Claude"], Some(1),
/// "Codex") -> [Inherit (Codex), Codex, Claude] on Claude.
fn choice(
    label: &'static str,
    options: impl Iterator<Item = String>,
    selected: Option<usize>,
    below: &str,
    language: AppLanguage,
) -> FormField {
    let inherit = match below {
        "" => i18n::text(language, "Inherit").to_owned(),
        below => i18n::text_with_arg(language, "Inherit ({value})", "{value}", below),
    };
    FormField::Choice {
        label: i18n::text(language, label).to_owned(),
        options: std::iter::once(inherit).chain(options).collect(),
        selected: selected.map_or(0, |at| at + 1),
    }
}

/// The Claude profiles a role may pick: those on this machine, and the saved one even when its
/// file is gone (so saving another field keeps it). Example: (["work"], "old") -> ["work",
/// "old"].
fn claude_profiles(app: &WorkspaceApp, saved: &str) -> Vec<String> {
    let mut names = app.ctl.claude_provider_names.clone();
    if !saved.is_empty() && !names.iter().any(|name| name == saved) {
        names.push(saved.to_owned());
    }
    names
}

/// The fields of one CLI under its heading: model, effort, provider. Example: Codex -> ["──
/// Codex ──", Model "gpt-x", Effort < Inherit (xhigh) >, Provider "acme"].
fn cli_section(
    app: &WorkspaceApp,
    kind: AgentKind,
    role: SettingRole,
    set: &NmkModels,
    below: (&NmkModels, &NmkModels),
) -> [FormField; 4] {
    let language = app.ctl.app_language;
    let own = set.role(role);
    let model = own.models.get(kind);
    let levels = Effort::levels(kind);
    let name = below.0.provider(role, kind, below.1).unwrap_or_default();
    let provider = match kind {
        AgentKind::Codex => FormField::Text {
            label: i18n::text(language, "Provider").to_owned(),
            value: own.provider.clone(),
        },
        AgentKind::Claude => {
            let profiles = claude_profiles(app, &own.claude_provider);
            let at = profiles
                .iter()
                .position(|name| *name == own.claude_provider);
            choice("Provider", profiles.into_iter(), at, name, language)
        }
    };
    [
        FormField::Section {
            label: kind.title().to_owned(),
        },
        FormField::Text {
            label: i18n::text(language, "Model").to_owned(),
            value: model.model.clone(),
        },
        choice(
            "Effort",
            levels.iter().map(|level| level.as_str().to_owned()),
            model
                .effort
                .and_then(|now| levels.iter().position(|level| *level == now)),
            below.0.effort(role, kind, below.1).as_str(),
            language,
        ),
        provider,
    ]
}

/// The form of one role in an NS (None: the global set) with the saved values. Example: (Main,
/// M) -> "Main · M · empty inherits": CLI, then the Codex and the Claude section.
fn form(
    app: &WorkspaceApp,
    index: usize,
    model: &NmkView,
    ns: Option<&str>,
    role: SettingRole,
) -> FormDialog {
    let language = app.ctl.app_language;
    let tr = |source: &'static str| i18n::text(language, source);
    let mut settings = app.ctl.workspace.nmk_model_settings(index);
    let set = settings.set_mut(ns).clone();
    // The global set inherits what gsdv has built in.
    let built_in = NmkModels::default();
    let below = match ns {
        Some(_) => (&settings.global, &settings.global),
        None => (&built_in, &built_in),
    };
    let kinds = AgentKind::all();
    let workspace = app.ctl.workspace.slots[index].data.agent_kind;
    let mut fields = vec![choice(
        "CLI",
        kinds.iter().map(|kind| kind.title().to_owned()),
        set.role(role)
            .agent
            .and_then(|now| kinds.iter().position(|kind| *kind == now)),
        below.0.agent(role, below.1).unwrap_or(workspace).title(),
        language,
    )];
    for kind in kinds {
        fields.extend(cli_section(app, kind, role, &set, below));
    }
    let place = match ns {
        Some(id) => model.ns(id).map_or(id, |ns| ns.label.as_str()),
        None => tr("Global defaults"),
    };
    FormDialog {
        title: format!("{place} · {} · {}", tr(role.title()), tr("empty inherits")),
        fields,
        active: 0,
        submit: FormSubmit::NmkSettings(
            app.ctl.workspace.slots[index].data.path.clone(),
            Scope {
                ns: ns.map(str::to_owned),
                role,
            },
        ),
        // The global set can be given to every NS at once.
        second_submit: ns.is_none().then(|| tr("[Submit to all NS]").to_owned()),
        error: None,
    }
}

/// The save action of a submitted form: the settings as they are now with this scope's fields
/// changed; with `all_ns` every NS of the workspace also drops its own set of this role and follows
/// the global one. Example: {main, M} with Codex model "gpt-x" -> SaveSettings{main: {m: gpt-x}, the
/// rest as saved}; a workspace closed meanwhile -> Err.
pub(super) fn submit(
    form: &FormDialog,
    path: &Path,
    scope: &Scope,
    all_ns: bool,
    app: &WorkspaceApp,
) -> std::result::Result<TuiAppAction, String> {
    let index = app
        .ctl
        .workspace
        .slot_index_by_path(path)
        .ok_or("the workspace is closed")?;
    let mut settings = app.ctl.workspace.nmk_model_settings(index);
    let own = settings.set_mut(scope.ns.as_deref()).role_mut(scope.role);
    // Field 0 is the CLI; each CLI then takes a heading and three fields.
    let picked = |at: usize| form_choice(form, at).checked_sub(1);
    let kinds = AgentKind::all();
    own.agent = picked(0).and_then(|at| kinds.get(at).copied());
    for (section, kind) in kinds.into_iter().enumerate() {
        let at = 2 + section * 4;
        let model = own.models.get_mut(kind);
        model.model = form_text(form, at);
        model.effort = picked(at + 1).and_then(|at| Effort::levels(kind).get(at).copied());
        match kind {
            AgentKind::Codex => own.provider = form_text(form, at + 2),
            AgentKind::Claude => {
                let profiles = claude_profiles(app, &own.claude_provider);
                own.claude_provider = picked(at + 2)
                    .and_then(|at| profiles.get(at).cloned())
                    .unwrap_or_default();
            }
        }
    }
    if all_ns {
        settings.follow_global(&[scope.role]);
    }
    Ok(TuiAppAction::Nmk(
        path.to_owned(),
        NmkAction::SaveSettings(Box::new(settings)),
    ))
}

/// What to ask before `action` is queued: a save of role settings that restarts running agents
/// says which. Example: M's provider changed while m1 runs -> Some("Save and restart m1 now? …");
/// nobody restarts, or another action -> None.
pub(super) fn question(action: &TuiAppAction, app: &WorkspaceApp) -> Option<String> {
    let TuiAppAction::Nmk(path, NmkAction::SaveSettings(settings)) = action else {
        return None;
    };
    let runtime = &app.ctl.workspace;
    let index = runtime.slot_index_by_path(path)?;
    runtime.nmk_settings_question(index, settings, app.ctl.app_language)
}
