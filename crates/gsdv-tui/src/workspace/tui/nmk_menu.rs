//! What the TUI NMK view puts first in the quick actions panel: a right click anywhere in it, `m`
//! in the lists, an agent's `⋯` and 「操作」 over its open terminal open that panel. The entries are
//! core's ([`NmkView::menu`]); here each gets what the TUI does for it.
use super::*;
use gsdv_core::nmk_view::{MenuOp, Named, NmkView};

/// The entries for `agent`'s row or terminal and for the row of document `node` (None: elsewhere) while NS `ns` shows.
/// Example: m1 with c34 open ->
/// ["Restart" -> confirm, "New session…" -> confirm, "Stop" -> confirm, "Overview", "Role
/// settings" ▸, "New NS" -> form, "Pause workspace" -> confirm].
pub(super) fn items(
    app: &WorkspaceApp,
    model: &NmkView,
    (agent, node): (Option<&str>, Option<&str>),
    ns: &str,
) -> Vec<MenuItem> {
    let index = app.ctl.active_workspace();
    let workspace = &app.ctl.workspace.slots[index].data.path;
    let language = app.ctl.app_language;
    let mut items = Vec::new();
    for entry in model.menu(agent, node, ns, language).into_iter().flatten() {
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
            (MenuOp::Rename { of, name }, _) => MenuItem {
                label: entry.label.to_owned(),
                action: Some(MenuAction::Form(rename_form(
                    workspace.clone(),
                    of,
                    name,
                    language,
                ))),
            },
        });
    }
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
        second_submit: None,
        error: None,
    }
}

/// The 「改名」 form of an NS, an M or an N, with the name it has. Example: (m1, "alpha") -> "billing"
/// typed -> m1 is called so.
fn rename_form(workspace: PathBuf, of: Named, name: String, language: AppLanguage) -> FormDialog {
    let (Named::Ns(id) | Named::Agent(id)) = &of;
    FormDialog {
        title: format!("{} · {id}", i18n::text(language, "Rename")),
        fields: vec![FormField::Text {
            label: i18n::text(language, "New name").to_owned(),
            value: name,
        }],
        active: 0,
        submit: FormSubmit::NmkRename(workspace, of),
        second_submit: None,
        error: None,
    }
}
