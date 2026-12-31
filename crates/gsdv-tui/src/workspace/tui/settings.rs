//! TUI 全局设置表单。

use super::*;

/// 构造与 GUI 共享同一份持久化数据的设置表单：网络代理，和网页的用户名、密码。
///
/// 适用场景：底栏 Settings。示例：已启用 SOCKS 代理 -> 表单回显 On 与原 URL。
pub(super) fn network_settings_form(app: &WorkspaceApp) -> FormDialog {
    let tr = |key| i18n::text(app.ctl.app_language, key);
    FormDialog {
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
                label: tr("Web page").to_string(),
            },
            FormField::Text {
                label: tr("Web user name").to_string(),
                value: app.ctl.runtime_settings.remote_server_user.clone(),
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
    }
}
