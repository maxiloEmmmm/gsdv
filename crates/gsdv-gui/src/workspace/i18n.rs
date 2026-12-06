use crate::workspace::data::AppLanguage;

/// 让组件继承当前应用语言，例如日文设置对应弹层的「閉じる」。
pub(crate) fn apply_component_locale(ctx: &eframe::egui::Context, language: AppLanguage) {
    let locale = match language {
        AppLanguage::English => egui_antd::AntLocale::EnUs,
        AppLanguage::Chinese => egui_antd::AntLocale::ZhCn,
        AppLanguage::Japanese => egui_antd::AntLocale::JaJp,
    };
    locale.apply(ctx);
}

/// 返回所有可选界面语言，适用于设置页下拉框。
pub(crate) fn app_languages() -> &'static [AppLanguage] {
    &[
        AppLanguage::English,
        AppLanguage::Chinese,
        AppLanguage::Japanese,
    ]
}

/// 返回语言自身的显示名，避免当前语言不可读时无法切换。
pub(crate) fn language_label(language: AppLanguage) -> &'static str {
    match language {
        AppLanguage::English => "English",
        AppLanguage::Chinese => "中文",
        AppLanguage::Japanese => "日本語",
    }
}

pub(crate) use gsdv_core::i18n::{text, text_with_arg};
