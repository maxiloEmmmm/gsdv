//! The session-long warning that the store file could not be read and nothing is saved.

use super::*;

impl GsdvGuiApp {
    /// Paint the warning banner across the top of the window while the store is unreadable;
    /// nothing is drawn when it was read. The reason carries the path, line and column.
    /// Example: Some("~/.gsdv/store: unknown variant `merged` … at line 3 column 20") ->
    /// "Store unreadable (file kept, nothing will be saved): ~/.gsdv/store: unknown variant …".
    pub(super) fn store_unreadable_banner(&self, root: &mut egui::Ui) {
        let Some(reason) = self.ctl.store_unreadable.as_deref() else {
            return;
        };
        let text = i18n::text_with_arg(
            self.ctl.app_language,
            "Store unreadable (file kept, nothing will be saved): {reason}",
            "{reason}",
            reason,
        );
        Panel::top("store_unreadable_banner")
            .frame(Frame::new())
            .show(root, |ui| {
                egui_antd::alert_with(
                    ui,
                    &text,
                    None,
                    egui_antd::AlertOptions {
                        status: egui_antd::Status::Warning,
                        show_icon: true,
                        banner: true,
                        ..Default::default()
                    },
                    |_| (),
                );
            });
    }
}
