use super::*;
#[derive(Clone, Copy)]
pub struct HelpShortcut {
    pub keys: &'static [&'static str],
    pub action: &'static str,
    pub area: &'static str,
}

/// Shared dialogs operations for a workspace event loop.
pub trait DialogsActions: WorkspaceHost {
    /// 在 drain 中更换主弹窗，例如关闭工作流面板会一并关闭其二级确认。
    fn set_active_app_dialog(&mut self, dialog: Option<AppDialog>) {
        let was_settings = matches!(
            self.layer(LayerKind::App),
            Some(AppLayer::App(AppDialog::Settings))
        );
        let is_settings = matches!(dialog, Some(AppDialog::Settings));
        if is_settings && !was_settings {
            self.network_settings_dialog_baseline = Some(self.workspace.network_settings.clone());
        } else if was_settings && !is_settings {
            self.network_settings_dialog_baseline = None;
        }
        if !matches!(dialog, Some(AppDialog::WorkflowQuickModal)) {
            self.set_workflow_quick_overlay_dialog(None);
        }
        self.set_layer(LayerKind::App, dialog.map(AppLayer::App));
    }
    /// 在工作流面板之上开启或关闭确认层，例如取消 -> 面板草稿保留。
    fn set_workflow_quick_overlay_dialog(&mut self, dialog: Option<AppDialog>) {
        self.set_layer(LayerKind::Quick, dialog.map(AppLayer::Quick));
    }
}
impl<H: WorkspaceHost> DialogsActions for H {}
