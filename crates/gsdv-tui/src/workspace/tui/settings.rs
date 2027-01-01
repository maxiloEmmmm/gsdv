//! TUI 全局设置表单。

use super::*;
use gsdv_core::codex_extras::{CodexExtra, CodexExtras};

/// Where the switches of `CodexExtra::ALL` begin in the form, below their heading.
const CODEX_FIELDS: usize = 7;

/// 构造与 GUI 共享同一份持久化数据的设置表单：网络代理、网页的密码（空着就不用登录）、
/// Codex 插件和内置 skill 各自的开关（直接改 Codex 的 config.toml）。
///
/// 适用场景：底栏 Settings。示例：已启用 SOCKS 代理 -> 表单回显 On 与原 URL。
pub(super) fn network_settings_form(app: &WorkspaceApp) -> FormDialog {
    let tr = |key| i18n::text(app.ctl.app_language, key);
    let mut form = FormDialog {
        title: tr("Network Proxy").to_string(),
        fields: vec![
            FormField::Choice {
                label: tr("Enable proxy").to_string(),
                options: vec![tr("Off").to_string(), tr("On").to_string()],
                selected: usize::from(app.ctl.workspace.network_settings.proxy_enabled),
            },
            FormField::Text {
                label: tr("Proxy URL").to_string(),
                value: app.ctl.workspace.network_settings.proxy.clone(),
            },
            FormField::Choice {
                label: tr("Mirror protocol").to_string(),
                options: vec![tr("Off").to_string(), tr("On").to_string()],
                selected: usize::from(app.ctl.workspace.network_settings.mirror_proxy_protocol),
            },
            FormField::Text {
                label: tr("Additional no_proxy").to_string(),
                value: app.ctl.workspace.network_settings.no_proxy.clone(),
            },
            FormField::Section {
                label: format!("{} · {}", tr("Web page"), tr("empty: no login")),
            },
            FormField::Text {
                label: tr("Web password").to_string(),
                value: app.ctl.runtime_settings.remote_server_password.clone(),
            },
        ],
        active: 0,
        submit: FormSubmit::NetworkSettings,
        second_submit: None,
        error: None,
    };
    let heading = |more: &str| FormField::Section {
        label: format!("{} · {more}", tr("Codex")),
    };
    match &app.ctl.codex_extras {
        Some(Ok(now)) => {
            form.fields
                .push(heading(tr("Edits Codex's config.toml, for new chats.")));
            debug_assert_eq!(form.fields.len(), CODEX_FIELDS);
            form.fields
                .extend(CodexExtra::ALL.map(|extra| FormField::Choice {
                    label: tr(extra.name()).to_string(),
                    options: vec![tr("Off").to_string(), tr("On").to_string()],
                    selected: usize::from(now.is_on(extra)),
                }));
            form.second_submit = Some(tr("[Save, imagegen only]").to_owned());
        }
        Some(Err(error)) => form.fields.push(heading(error)),
        None => {}
    }
    form
}

/// What the form asks of Codex; `only` is the second button, which leaves only images. None when the form
/// has no switches. Example: all five Off -> nothing of it stays on.
pub(super) fn codex_extras(form: &FormDialog, only: bool) -> Option<CodexExtras> {
    form.fields.get(CODEX_FIELDS)?;
    let chosen = CodexExtra::ALL
        .into_iter()
        .enumerate()
        .fold(CodexExtras::ONLY_IMAGEGEN, |all, (at, extra)| {
            all.with(extra, form_choice(form, CODEX_FIELDS + at) == 1)
        });
    Some(if only {
        CodexExtras::ONLY_IMAGEGEN
    } else {
        chosen
    })
}
