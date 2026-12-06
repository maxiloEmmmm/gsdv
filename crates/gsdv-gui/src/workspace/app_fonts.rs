//! 字体发现、字体设置解析和运行时字体应用。
//!
//! 该模块只处理字体相关业务：扫描系统字体、规范化 store 字体配置，
//! 以及把最终字体链注入 egui/theme。

use super::*;

#[derive(Clone, Copy)]
enum FontSurfaceTarget {
    Terminal,
    Editor,
}

pub(super) fn editor_font_id(settings: &data::FontSurfaceSettings) -> egui::FontId {
    surface_font_id(settings, FontSurfaceTarget::Editor)
}

/// 返回继承默认配置后的 Markdown editor 字体。
pub(super) fn effective_editor_font_id(settings: &FontSettings) -> egui::FontId {
    let mut editor = effective_font_surface_settings(settings, &settings.editor);
    if settings.editor.family == data::FontFamilySetting::Default {
        editor.size = settings.editor.size;
    }
    editor_font_id(&editor)
}

pub(super) fn notification_font_id(settings: &data::FontSurfaceSettings) -> egui::FontId {
    surface_font_id(settings, FontSurfaceTarget::Terminal)
}

/// Returns the effective terminal font size without cloning full font settings.
pub(super) fn terminal_font_size_for_kind(
    settings: &FontSettings,
    kind: TerminalSurfaceKind,
) -> f32 {
    match kind {
        TerminalSurfaceKind::Agent => effective_surface_font_size(settings, &settings.agent),
        TerminalSurfaceKind::Workspace | TerminalSurfaceKind::Helix => {
            effective_surface_font_size(settings, &settings.terminal)
        }
    }
}

fn surface_font_id(
    settings: &data::FontSurfaceSettings,
    target: FontSurfaceTarget,
) -> egui::FontId {
    egui::FontId::new(
        settings.size.clamp(9.0, 28.0),
        match target {
            FontSurfaceTarget::Terminal => theme::terminal_system_font_family(),
            FontSurfaceTarget::Editor => theme::editor_system_font_family(),
        },
    )
}

/// 让内容差异面板跟随 Markdown editor 字体链。
pub(super) fn apply_editor_content_font_style(ui: &mut Ui, settings: &FontSettings) {
    let font = effective_editor_font_id(settings);
    let small_size = (font.size - 2.0).clamp(9.0, 28.0);
    let mut style = ui.style().as_ref().clone();
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(font.size, font.family.clone()),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(font.size, font.family.clone()),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(small_size, font.family.clone()),
    );
    style.text_styles.insert(egui::TextStyle::Monospace, font);
    ui.set_style(style);
}

/// Resolves only the inherited font size for a surface.
pub(super) fn effective_surface_font_size(
    settings: &FontSettings,
    surface: &data::FontSurfaceSettings,
) -> f32 {
    if surface.family == data::FontFamilySetting::Default {
        settings.default_fonts.size
    } else {
        surface.size
    }
}

pub(super) fn apply_runtime_fonts(ctx: &egui::Context, settings: &FontSettings) {
    let fonts = build_runtime_font_definitions(settings);
    theme::apply_runtime_font_definitions(ctx, fonts);
}

/// 构建运行时字体定义，适用于后台任务先完成字体文件读取。
pub(super) fn build_runtime_font_definitions(settings: &FontSettings) -> egui::FontDefinitions {
    let ui_fallback_font_path = fallback_system_font_path(&settings.default_fonts);
    let agent = effective_font_surface_settings(settings, &settings.agent);
    let terminal = effective_font_surface_settings(settings, &settings.terminal);
    let editor = effective_font_surface_settings(settings, &settings.editor);
    let agent_font_path = system_font_path(&agent);
    let agent_fallback_font_path = fallback_system_font_path(&agent);
    let terminal_font_path = system_font_path(&terminal);
    let terminal_fallback_font_path = fallback_system_font_path(&terminal);
    let editor_font_path = system_font_path(&editor);
    let editor_fallback_font_path = fallback_system_font_path(&editor);
    theme::runtime_font_definitions(
        ui_fallback_font_path.as_deref(),
        agent.family,
        agent_font_path.as_deref(),
        agent_fallback_font_path.as_deref(),
        terminal.family,
        terminal_font_path.as_deref(),
        terminal_fallback_font_path.as_deref(),
        editor.family,
        editor_font_path.as_deref(),
        editor_fallback_font_path.as_deref(),
    )
}

/// Resolves a surface font against the global default chain.
pub(super) fn effective_font_surface_settings(
    settings: &FontSettings,
    surface: &data::FontSurfaceSettings,
) -> data::FontSurfaceSettings {
    if surface.family == data::FontFamilySetting::Default {
        settings.default_fonts.clone()
    } else {
        let mut resolved = surface.clone();
        if resolved.fallback_system_path.is_none() {
            resolved.fallback_system_name = settings.default_fonts.fallback_system_name.clone();
            resolved.fallback_system_path = settings.default_fonts.fallback_system_path.clone();
        }
        resolved
    }
}

/// Returns the selected primary system font path when it can be loaded.
pub(super) fn system_font_path(settings: &data::FontSurfaceSettings) -> Option<PathBuf> {
    if settings.family != data::FontFamilySetting::System {
        return None;
    }
    settings
        .system_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|path| path.is_file())
}

/// Returns the selected fallback system font path when it can be loaded.
pub(super) fn fallback_system_font_path(settings: &data::FontSurfaceSettings) -> Option<PathBuf> {
    settings
        .fallback_system_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|path| path.is_file())
}

/// Builds the first-run font defaults from the discovered system font list.
pub(super) fn initial_font_settings(system_fonts: &[SystemFontEntry]) -> FontSettings {
    let primary = preferred_primary_font(system_fonts);
    let fallback = preferred_fallback_font(system_fonts);
    FontSettings {
        default_fonts: data::FontSurfaceSettings {
            family: if primary.is_some() {
                data::FontFamilySetting::System
            } else {
                data::FontFamilySetting::Monospace
            },
            size: 14.0,
            system_name: primary.map(|font| font.name.clone()),
            system_path: primary.map(|font| font.path.to_string_lossy().to_string()),
            fallback_system_name: fallback.map(|font| font.name.clone()),
            fallback_system_path: fallback.map(|font| font.path.to_string_lossy().to_string()),
        },
        agent: default_inherited_font_surface_settings(),
        terminal: default_inherited_font_surface_settings(),
        editor: default_inherited_font_surface_settings(),
    }
}

/// Finds a code-friendly primary font for first-run defaults.
pub(super) fn preferred_primary_font(system_fonts: &[SystemFontEntry]) -> Option<&SystemFontEntry> {
    preferred_font_by_keywords(
        system_fonts,
        &[
            "firacoderegular",
            "firacode",
            "jetbrainsmonoregular",
            "jetbrainsmono",
            "cascadiacode",
            "cascadiamono",
            "dejavusansmono",
            "notosansmono",
            "consola",
            "menlo",
        ],
    )
}

/// Builds inherited per-surface font settings for first-run defaults.
pub(super) fn default_inherited_font_surface_settings() -> data::FontSurfaceSettings {
    data::FontSurfaceSettings {
        family: data::FontFamilySetting::Default,
        ..data::FontSurfaceSettings::default()
    }
}

pub(super) fn font_matches_filter_key(font: &SystemFontEntry, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    font.search_key.contains(filter) || fuzzy_subsequence_match(&font.search_key, filter)
}

pub(super) fn fuzzy_subsequence_match(value: &str, filter: &str) -> bool {
    let mut chars = value.chars();
    filter.chars().all(|needle| chars.any(|ch| ch == needle))
}

pub(super) use gsdv_core::workspace::fonts::*;
