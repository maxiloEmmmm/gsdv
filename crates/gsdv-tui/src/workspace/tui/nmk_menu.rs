//! The menu of the TUI NMK view: a right click anywhere in it, `m` in the lists, an agent's `⋯`
//! and 「操作」 over its open terminal. What it holds is core's ([`NmkView::menu`]); here each entry
//! gets what the TUI does for it, and the quick actions of every page come last.
use super::*;
use gsdv_core::nmk_view::{MenuOp, NmkView};

/// The menu opened on `agent`'s row or terminal (None: elsewhere). Example: m1 with c34 open ->
/// ["Restart" -> confirm, "New session…" -> confirm, "Stop" -> confirm, ─, "Overview", "Role
/// settings" ▸, "New NS" -> form, "Pause workspace" -> confirm, ─, "Quick actions"].
pub(super) fn items(app: &WorkspaceApp, model: &NmkView, agent: Option<&str>) -> Vec<MenuItem> {
    let index = app.ctl.active_workspace();
    let workspace = &app.ctl.workspace.slots[index].data.path;
    let language = app.ctl.app_language;
    let mut items = Vec::new();
    for entry in model.menu(agent, language).into_iter().flat_map(|group| {
        // A separator behind each group: the quick actions follow the last one.
        group.into_iter().map(Some).chain([None])
    }) {
        let Some(entry) = entry else {
            items.push(menu_separator());
            continue;
        };
        items.push(match (entry.op, entry.confirm) {
            (MenuOp::Act(action), confirm) => {
                let action = TuiAppAction::Nmk(workspace.clone(), action);
                match confirm {
                    Some(message) => menu_confirm(entry.label, &message, action),
                    None => menu_queue(entry.label, action),
                }
            }
            (MenuOp::Settings, _) => menu_submenu(
                entry.label,
                quick_icons::SETTINGS,
                nmk_settings::menu(app, index, model),
            ),
            (MenuOp::NewNs, _) => MenuItem {
                label: entry.label.to_owned(),
                action: Some(MenuAction::Form(new_ns_form(workspace.clone(), language))),
            },
        });
    }
    items.push(MenuItem {
        label: i18n::text(language, "Quick actions").to_owned(),
        action: Some(MenuAction::QuickActions),
    });
    items
}

/// The 「新建 NS」 form: the new NS's ID (letters, digits, -) and name. Example: ("search",
/// "Search") -> NS search with its main dialogue c-search.
fn new_ns_form(workspace: PathBuf, language: AppLanguage) -> FormDialog {
    FormDialog {
        title: i18n::text(language, "New NS").to_owned(),
        fields: vec![
            FormField::Text {
                label: i18n::text(language, "NS ID (a-z, 0-9, -)").to_owned(),
                value: String::new(),
            },
            FormField::Text {
                label: i18n::text(language, "Name").to_owned(),
                value: String::new(),
            },
        ],
        active: 0,
        submit: FormSubmit::NewNs(workspace),
        error: None,
    }
}
