//! The NMK role settings in the TUI: a menu of what applies now (per role, the shared Codex
//! provider, the global defaults) and one form per entry. Saving is
//! [`NmkAction::SaveSettings`]; the menu also lists the running agents still on older settings
//! with their restart.
use super::*;
use gsdv_core::nmk_ledger::AgentRole;
use gsdv_core::nmk_model::{Effort, RoleModels};
use gsdv_core::nmk_view::{AgentOp, NmkAction, NmkView, SettingsDue};

/// What one form edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    /// One role of this workspace, e.g. Role(M).
    Role(AgentRole),
    /// This workspace's shared Codex provider.
    Shared,
    /// The global CLI and Codex provider.
    Global,
    /// The global model and effort of one role, e.g. GlobalRole(N).
    GlobalRole(AgentRole),
}

/// A role's name in the forms, e.g. Main -> "Main dialogue", M -> "M".
fn role_name(role: AgentRole, language: AppLanguage) -> &'static str {
    match role {
        AgentRole::Main => i18n::text(language, "Main dialogue"),
        _ => role.title(),
    }
}

/// The settings menu of the workspace at `index`. Example: ["Main dialogue: codex · …", "N: …",
/// "M: claude · …", "Shared Codex provider: frank", "Global defaults" ▸, "m1: Restart to apply
/// the settings"].
pub(super) fn menu(app: &WorkspaceApp, index: usize, model: &NmkView) -> Vec<MenuItem> {
    let language = app.ctl.app_language;
    let runtime = &app.ctl.workspace;
    let ws = &runtime.slots[index].data;
    let entry = |label: String, scope: Scope| MenuItem {
        label,
        action: Some(MenuAction::Form(form(app, index, scope))),
    };
    let mut items: Vec<MenuItem> = AgentRole::ALL
        .into_iter()
        .map(|role| {
            let choice = runtime.nmk_role_choice(ws, role, None);
            entry(
                format!("{}: {}", role_name(role, language), choice.line()),
                Scope::Role(role),
            )
        })
        .collect();
    items.push(menu_separator());
    items.push(entry(
        i18n::text(language, "Shared Codex provider").to_owned(),
        Scope::Shared,
    ));
    let mut global = vec![entry("CLI".to_owned(), Scope::Global)];
    global.extend(AgentRole::ALL.into_iter().map(|role| {
        entry(
            role_name(role, language).to_owned(),
            Scope::GlobalRole(role),
        )
    }));
    items.push(menu_submenu(
        i18n::text(language, "Global defaults"),
        quick_icons::SETTINGS,
        global,
    ));
    if !model.due.is_empty() {
        items.push(menu_separator());
    }
    for (id, due) in &model.due {
        let op = match due {
            SettingsDue::Restart => AgentOp::Restart,
            SettingsDue::NewSession => AgentOp::NewSession,
        };
        let position = model
            .agent_ops(id, language)
            .iter()
            .position(|entry| entry.op == op);
        if let Some(at) = position {
            let mut item = nmk_agent_menu::items(model, &ws.path, id, language).swap_remove(at);
            item.label = format!("{id}: {}", due.text(language));
            items.push(item);
        }
    }
    items
}

/// The Choice of an effort, "Inherit" first. Example: (Claude, Some(High)) -> [Inherit, medium,
/// high] on high.
fn effort_field(
    label: &'static str,
    kind: AgentKind,
    now: Option<Effort>,
    language: AppLanguage,
) -> FormField {
    let levels = Effort::levels(kind);
    FormField::Choice {
        label: i18n::text(language, label).to_owned(),
        options: std::iter::once(i18n::text(language, "Inherit").to_owned())
            .chain(levels.iter().map(|level| level.as_str().to_owned()))
            .collect(),
        selected: now
            .and_then(|now| levels.iter().position(|level| *level == now))
            .map_or(0, |at| at + 1),
    }
}

/// The Choice of a CLI, "Inherit" first. Example: Some(Claude) -> [Inherit, Codex, Claude] on
/// Claude.
fn cli_field(now: Option<AgentKind>, language: AppLanguage) -> FormField {
    let kinds = AgentKind::all();
    FormField::Choice {
        label: "CLI".to_owned(),
        options: std::iter::once(i18n::text(language, "Inherit").to_owned())
            .chain(kinds.iter().map(|kind| kind.title().to_owned()))
            .collect(),
        selected: now
            .and_then(|now| kinds.iter().position(|kind| *kind == now))
            .map_or(0, |at| at + 1),
    }
}

/// A text field of a form. Example: ("Codex model", "gpt-x") -> Text {…}.
fn text_field(label: &'static str, value: &str, language: AppLanguage) -> FormField {
    FormField::Text {
        label: i18n::text(language, label).to_owned(),
        value: value.to_owned(),
    }
}

/// Model and effort of both CLIs, in form order: Codex model, Codex effort, Claude model,
/// Claude effort.
fn model_fields(models: &RoleModels, language: AppLanguage) -> [FormField; 4] {
    [
        text_field("Codex model", &models.codex.model, language),
        effort_field(
            "Codex effort",
            AgentKind::Codex,
            models.codex.effort,
            language,
        ),
        text_field("Claude model", &models.claude.model, language),
        effort_field(
            "Claude effort",
            AgentKind::Claude,
            models.claude.effort,
            language,
        ),
    ]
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

/// The form of `scope` with the saved values. Example: Role(M) -> "M · This workspace · next
/// start · empty inherits" with CLI, Codex model / effort, Claude model / effort, Codex
/// provider, Claude provider.
fn form(app: &WorkspaceApp, index: usize, scope: Scope) -> FormDialog {
    let language = app.ctl.app_language;
    let tr = |source: &'static str| i18n::text(language, source);
    let settings = app.ctl.workspace.nmk_model_settings(index);
    let (name, place, fields) = match scope {
        Scope::Role(role) => {
            let saved = settings.models.role(role);
            let profiles = claude_profiles(app, &saved.claude_provider);
            let mut fields = vec![cli_field(saved.agent, language)];
            fields.extend(model_fields(&saved.models, language));
            fields.push(text_field("Codex provider", &saved.provider, language));
            fields.push(FormField::Choice {
                label: tr("Claude provider").to_owned(),
                selected: profiles
                    .iter()
                    .position(|name| *name == saved.claude_provider)
                    .map_or(0, |at| at + 1),
                options: std::iter::once(tr("Inherit").to_owned())
                    .chain(profiles)
                    .collect(),
            });
            (role_name(role, language), "This workspace", fields)
        }
        Scope::Shared => (
            tr("Shared Codex provider"),
            "This workspace",
            vec![text_field(
                "Codex provider",
                &settings.models.model_provider,
                language,
            )],
        ),
        Scope::Global => (
            "CLI",
            "Global defaults",
            vec![
                cli_field(settings.defaults.agent, language),
                text_field("Codex provider", &settings.defaults.provider, language),
            ],
        ),
        Scope::GlobalRole(role) => (
            role_name(role, language),
            "Global defaults",
            model_fields(&settings.defaults.roles[role.index()], language).into(),
        ),
    };
    FormDialog {
        title: format!(
            "{name} · {} · {} · {}",
            tr(place),
            tr("next start"),
            tr("empty inherits")
        ),
        fields,
        active: 0,
        submit: FormSubmit::NmkSettings(app.ctl.workspace.slots[index].data.path.clone(), scope),
        error: None,
    }
}

/// The CLI chosen in field `at`, e.g. Inherit -> None, Claude -> Some(Claude).
fn cli_of(form: &FormDialog, at: usize) -> Option<AgentKind> {
    let choice = form_choice(form, at).checked_sub(1)?;
    AgentKind::all().get(choice).copied()
}

/// The effort chosen in field `at`, e.g. (Codex, "xhigh" picked) -> Some(XHigh).
fn effort_of(form: &FormDialog, at: usize, kind: AgentKind) -> Option<Effort> {
    let choice = form_choice(form, at).checked_sub(1)?;
    Effort::levels(kind).get(choice).copied()
}

/// Read [`model_fields`] back from field `at` on. Example: ["gpt-x", xhigh, "", Inherit] ->
/// codex {gpt-x, XHigh}, claude inheriting.
fn read_models(form: &FormDialog, at: usize, models: &mut RoleModels) {
    models.codex.model = form_text(form, at);
    models.codex.effort = effort_of(form, at + 1, AgentKind::Codex);
    models.claude.model = form_text(form, at + 2);
    models.claude.effort = effort_of(form, at + 3, AgentKind::Claude);
}

/// The save action of a submitted form: the settings as they are now with this scope's fields
/// changed. Example: Role(M) with Codex model "gpt-x" -> SaveSettings{models: {M: gpt-x, the
/// rest as saved}}; a workspace closed meanwhile -> Err.
pub(super) fn submit(
    form: &FormDialog,
    path: &Path,
    scope: Scope,
    app: &WorkspaceApp,
) -> std::result::Result<TuiAppAction, String> {
    let index = app
        .ctl
        .workspace
        .slot_index_by_path(path)
        .ok_or("the workspace is closed")?;
    let mut settings = app.ctl.workspace.nmk_model_settings(index);
    match scope {
        Scope::Role(role) => {
            let saved = settings.models.role_mut(role);
            let profiles = claude_profiles(app, &saved.claude_provider);
            saved.agent = cli_of(form, 0);
            read_models(form, 1, &mut saved.models);
            saved.provider = form_text(form, 5);
            saved.claude_provider = form_choice(form, 6)
                .checked_sub(1)
                .and_then(|at| profiles.get(at).cloned())
                .unwrap_or_default();
        }
        Scope::Shared => settings.models.model_provider = form_text(form, 0),
        Scope::Global => {
            settings.defaults.agent = cli_of(form, 0);
            settings.defaults.provider = form_text(form, 1);
        }
        Scope::GlobalRole(role) => {
            read_models(form, 0, &mut settings.defaults.roles[role.index()]);
        }
    }
    Ok(TuiAppAction::Nmk(
        path.to_owned(),
        NmkAction::SaveSettings(Box::new(settings)),
    ))
}
