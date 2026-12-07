use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    Style, TextStyle, Vec2, Visuals,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::workspace::data::FontFamilySetting;

pub use gsdv_core::data::ThemeMode;

pub fn configure(ctx: &egui::Context) {
    configure_fonts(
        ctx,
        None,
        FontFamilySetting::Monospace,
        None,
        None,
        FontFamilySetting::Monospace,
        None,
        None,
        FontFamilySetting::Monospace,
        None,
        None,
    );
    set_mode(ctx, ThemeMode::Dark);
}

/// Applies runtime-selected primary and fallback fonts to egui.
pub fn configure_runtime_fonts(
    ctx: &egui::Context,
    ui_fallback_font_path: Option<&Path>,
    agent_family: FontFamilySetting,
    agent_font_path: Option<&Path>,
    agent_fallback_font_path: Option<&Path>,
    terminal_family: FontFamilySetting,
    terminal_font_path: Option<&Path>,
    terminal_fallback_font_path: Option<&Path>,
    editor_family: FontFamilySetting,
    editor_font_path: Option<&Path>,
    editor_fallback_font_path: Option<&Path>,
) {
    ctx.set_fonts(runtime_font_definitions(
        ui_fallback_font_path,
        agent_family,
        agent_font_path,
        agent_fallback_font_path,
        terminal_family,
        terminal_font_path,
        terminal_fallback_font_path,
        editor_family,
        editor_font_path,
        editor_fallback_font_path,
    ));
}

/// 构建运行时字体定义，适用于后台提前读取字体文件。
pub fn runtime_font_definitions(
    ui_fallback_font_path: Option<&Path>,
    agent_family: FontFamilySetting,
    agent_font_path: Option<&Path>,
    agent_fallback_font_path: Option<&Path>,
    terminal_family: FontFamilySetting,
    terminal_font_path: Option<&Path>,
    terminal_fallback_font_path: Option<&Path>,
    editor_family: FontFamilySetting,
    editor_font_path: Option<&Path>,
    editor_fallback_font_path: Option<&Path>,
) -> FontDefinitions {
    build_font_definitions(
        ui_fallback_font_path,
        agent_family,
        agent_font_path,
        agent_fallback_font_path,
        terminal_family,
        terminal_font_path,
        terminal_fallback_font_path,
        editor_family,
        editor_font_path,
        editor_fallback_font_path,
    )
}

/// 应用后台构建好的字体定义。
pub fn apply_runtime_font_definitions(ctx: &egui::Context, fonts: FontDefinitions) {
    ctx.set_fonts(fonts);
}

/// Registers app font families with selected primary and fallback fonts.
fn configure_fonts(
    ctx: &egui::Context,
    ui_fallback_font_path: Option<&Path>,
    agent_family: FontFamilySetting,
    agent_font_path: Option<&Path>,
    agent_fallback_font_path: Option<&Path>,
    terminal_family: FontFamilySetting,
    terminal_font_path: Option<&Path>,
    terminal_fallback_font_path: Option<&Path>,
    editor_family: FontFamilySetting,
    editor_font_path: Option<&Path>,
    editor_fallback_font_path: Option<&Path>,
) {
    ctx.set_fonts(build_font_definitions(
        ui_fallback_font_path,
        agent_family,
        agent_font_path,
        agent_fallback_font_path,
        terminal_family,
        terminal_font_path,
        terminal_fallback_font_path,
        editor_family,
        editor_font_path,
        editor_fallback_font_path,
    ));
}

/// 组装 egui 字体表；调用者决定在哪个线程读取字体文件。
fn build_font_definitions(
    ui_fallback_font_path: Option<&Path>,
    agent_family: FontFamilySetting,
    agent_font_path: Option<&Path>,
    agent_fallback_font_path: Option<&Path>,
    terminal_family: FontFamilySetting,
    terminal_font_path: Option<&Path>,
    terminal_fallback_font_path: Option<&Path>,
    editor_family: FontFamilySetting,
    editor_font_path: Option<&Path>,
    editor_fallback_font_path: Option<&Path>,
) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut registered_system_fonts = BTreeMap::new();

    register_builtin_ui_fallback(
        &mut fonts,
        ui_fallback_font_path,
        &mut registered_system_fonts,
    );
    register_surface_font_family(
        &mut fonts,
        agent_system_font_family(),
        agent_family,
        "gsdv_agent_system_font",
        agent_font_path,
        "gsdv_agent_fallback_system_font",
        agent_fallback_font_path,
        &mut registered_system_fonts,
    );
    register_surface_font_family(
        &mut fonts,
        terminal_system_font_family(),
        terminal_family,
        "gsdv_terminal_system_font",
        terminal_font_path,
        "gsdv_terminal_fallback_system_font",
        terminal_fallback_font_path,
        &mut registered_system_fonts,
    );
    register_surface_font_family(
        &mut fonts,
        editor_system_font_family(),
        editor_family,
        "gsdv_editor_system_font",
        editor_font_path,
        "gsdv_editor_fallback_system_font",
        editor_fallback_font_path,
        &mut registered_system_fonts,
    );
    register_markdown_body_family(&mut fonts);
    register_markdown_strong_family(
        &mut fonts,
        markdown_body_font_family(),
        markdown_strong_font_family(),
        None,
    );
    register_markdown_strong_family(
        &mut fonts,
        terminal_system_font_family(),
        markdown_strong_monospace_font_family(),
        None,
    );

    fonts
}

/// 给 egui 内建 UI 字体族补 CJK fallback，适用于设置页和弹窗。
fn register_builtin_ui_fallback(
    fonts: &mut FontDefinitions,
    fallback_path: Option<&Path>,
    registered_system_fonts: &mut BTreeMap<(PathBuf, u32), String>,
) {
    let Some(fallback_name) = register_optional_system_font(
        fonts,
        registered_system_fonts,
        "gsdv_ui_fallback_system_font",
        fallback_path,
        None,
    ) else {
        return;
    };
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let mut family_fonts = base_family_fonts(fonts, family.clone());
        insert_after_primary(&mut family_fonts, fallback_name.clone());
        fonts.families.insert(family, family_fonts);
    }
}

/// Creates a surface family from the selected primary and fallback fonts.
fn register_surface_font_family(
    fonts: &mut FontDefinitions,
    family: FontFamily,
    selected_family: FontFamilySetting,
    font_name: &str,
    path: Option<&Path>,
    fallback_font_name: &str,
    fallback_path: Option<&Path>,
    registered_system_fonts: &mut BTreeMap<(PathBuf, u32), String>,
) {
    let mut family_fonts = match selected_family {
        FontFamilySetting::Default => base_family_fonts(fonts, FontFamily::Monospace),
        FontFamilySetting::Monospace => base_family_fonts(fonts, FontFamily::Monospace),
        FontFamilySetting::Proportional => base_family_fonts(fonts, FontFamily::Proportional),
        FontFamilySetting::System => {
            register_primary_system_font(fonts, registered_system_fonts, font_name, path)
                .map(|font_name| vec![font_name])
                .unwrap_or_else(|| base_family_fonts(fonts, FontFamily::Monospace))
        }
    };

    let primary_path = if selected_family == FontFamilySetting::System {
        path
    } else {
        None
    };
    if let Some(fallback_name) = register_optional_system_font(
        fonts,
        registered_system_fonts,
        fallback_font_name,
        fallback_path,
        primary_path,
    ) {
        insert_after_primary(&mut family_fonts, fallback_name);
    }
    fonts.families.insert(family, family_fonts);
}

/// Returns the current built-in family chain for a surface custom family.
fn base_family_fonts(fonts: &FontDefinitions, family: FontFamily) -> Vec<String> {
    fonts.families.get(&family).cloned().unwrap_or_default()
}

/// Loads the primary system font selected for a surface.
fn register_primary_system_font(
    fonts: &mut FontDefinitions,
    registered_system_fonts: &mut BTreeMap<(PathBuf, u32), String>,
    font_name: &str,
    path: Option<&Path>,
) -> Option<String> {
    register_system_font(fonts, registered_system_fonts, font_name, path?)
}

/// Loads an optional fallback font when it differs from the primary font.
fn register_optional_system_font(
    fonts: &mut FontDefinitions,
    registered_system_fonts: &mut BTreeMap<(PathBuf, u32), String>,
    font_name: &str,
    path: Option<&Path>,
    primary_path: Option<&Path>,
) -> Option<String> {
    let path = path.filter(|path| Some(*path) != primary_path)?;
    register_system_font(fonts, registered_system_fonts, font_name, path)
}

/// Registers a system font once per path and face index.
fn register_system_font(
    fonts: &mut FontDefinitions,
    registered_system_fonts: &mut BTreeMap<(PathBuf, u32), String>,
    font_name: &str,
    path: &Path,
) -> Option<String> {
    let face_index = preferred_font_face_index(path);
    let key = (path.to_path_buf(), face_index);
    if let Some(existing_name) = registered_system_fonts.get(&key) {
        return Some(existing_name.clone());
    }
    let bytes = fs::read(path).ok()?;
    let mut font_data = FontData::from_owned(bytes);
    font_data.index = face_index;
    let font_name = font_name.to_string();
    fonts
        .font_data
        .insert(font_name.clone(), Arc::new(font_data));
    registered_system_fonts.insert(key, font_name.clone());
    Some(font_name)
}

/// Chooses a stable face inside known TTC font collections.
fn preferred_font_face_index(path: &Path) -> u32 {
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return 0;
    };
    // Special logic:
    // Trigger: font settings store only the file path for a TTC collection.
    // Why: egui FontData needs a face index, and index 0 in Noto CJK is JP.
    // Prevents: Chinese fallback selecting the JP face and rendering wrong glyphs.
    if file_name.starts_with("NotoSansCJK") {
        2
    } else {
        0
    }
}

/// Keeps the fallback immediately after the primary font candidate.
fn insert_after_primary(family_fonts: &mut Vec<String>, fallback_name: String) {
    family_fonts.retain(|name| name != &fallback_name);
    if family_fonts.is_empty() {
        family_fonts.push(fallback_name);
    } else {
        family_fonts.insert(1, fallback_name);
    }
}

/// Markdown 正文字体族：比例 UI 字体打头（与界面文字一致），editor 字体链（含 CJK
/// fallback）垫在后面补字形。代码 span / 代码块仍走等宽族。
fn register_markdown_body_family(fonts: &mut FontDefinitions) {
    let mut family_fonts = base_family_fonts(fonts, FontFamily::Proportional);
    for name in base_family_fonts(fonts, editor_system_font_family()) {
        if !family_fonts.contains(&name) {
            family_fonts.push(name);
        }
    }
    fonts
        .families
        .insert(markdown_body_font_family(), family_fonts);
}

fn register_markdown_strong_family(
    fonts: &mut FontDefinitions,
    fallback_family: FontFamily,
    strong_family: FontFamily,
    strong_font: Option<(String, Vec<u8>)>,
) {
    let mut family_fonts = fonts
        .families
        .get(&fallback_family)
        .cloned()
        .unwrap_or_default();

    if let Some((name, bytes)) = strong_font {
        fonts
            .font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        family_fonts.insert(0, name);
    }

    fonts.families.insert(strong_family, family_fonts);
}

/// Markdown 正文（预览、Live Panel md 块）用的比例字体族。
pub fn markdown_body_font_family() -> FontFamily {
    FontFamily::Name(MARKDOWN_BODY_FAMILY.into())
}

pub fn markdown_strong_font_family() -> FontFamily {
    FontFamily::Name(MARKDOWN_STRONG_FAMILY.into())
}

pub fn markdown_strong_monospace_font_family() -> FontFamily {
    FontFamily::Name(MARKDOWN_STRONG_MONO_FAMILY.into())
}

pub fn markdown_monospace_font_family() -> FontFamily {
    terminal_system_font_family()
}

pub fn agent_system_font_family() -> FontFamily {
    FontFamily::Name(AGENT_SYSTEM_FAMILY.into())
}

pub fn terminal_system_font_family() -> FontFamily {
    FontFamily::Name(TERMINAL_SYSTEM_FAMILY.into())
}

pub fn editor_system_font_family() -> FontFamily {
    FontFamily::Name(EDITOR_SYSTEM_FAMILY.into())
}

pub fn set_mode(ctx: &egui::Context, mode: ThemeMode) {
    colors::set_mode(mode);
    ctx.set_global_style(style(mode));
    // Context-owned popups and child panels share tokens without altering specialist renderers.
    let tokens = match mode {
        ThemeMode::Light => egui_antd::Theme::LIGHT,
        ThemeMode::Dark => egui_antd::Theme::DARK,
    }
    .with_primary_color(egui_color(palette_for(mode).primary));
    egui_antd::ConfigProvider::new(tokens).install(
        ctx,
        egui_antd::ThemeMetrics::COMPACT,
        egui_antd::ComponentTokens::default(),
    );
}

pub fn is_dark() -> bool {
    current_mode() == ThemeMode::Dark
}

pub fn toggle_mode(ctx: &egui::Context) -> ThemeMode {
    let mode = if is_dark() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    set_mode(ctx, mode);
    mode
}

pub fn surface_elevated() -> Color32 {
    egui_color(palette().surface_elevated)
}
pub fn border() -> Color32 {
    egui_color(palette().border)
}

pub fn primary_soft() -> Color32 {
    egui_color(palette().primary_soft)
}

/// 从事件携带的颜色恢复提示类型，例如亮色主题发出的错误在切换暗色后仍显示错误图标。
pub fn toast_status(color: Color32) -> egui_antd::Status {
    if color == egui_color(LIGHT.danger) || color == egui_color(DARK.danger) {
        egui_antd::Status::Error
    } else if color == egui_color(LIGHT.warning) || color == egui_color(DARK.warning) {
        egui_antd::Status::Warning
    } else if color == egui_color(LIGHT.success) || color == egui_color(DARK.success) {
        egui_antd::Status::Success
    } else {
        egui_antd::Status::Info
    }
}

pub fn primary_border() -> Color32 {
    egui_color(palette().primary_border)
}
pub fn on_primary() -> Color32 {
    egui_color(palette().on_primary)
}
pub fn diff_insert_bg() -> Color32 {
    egui_color(palette().diff_insert_bg)
}
pub fn diff_delete_bg() -> Color32 {
    egui_color(palette().diff_delete_bg)
}
pub fn diff_hunk_bg() -> Color32 {
    egui_color(palette().diff_hunk_bg)
}
pub fn diff_metadata_bg() -> Color32 {
    egui_color(palette().diff_metadata_bg)
}
pub fn danger_soft() -> Color32 {
    egui_color(palette().danger_soft)
}
pub fn danger_border() -> Color32 {
    egui_color(palette().danger_border)
}
pub fn accent_soft(color: Color32) -> Color32 {
    let p = palette();
    if color == egui_color(p.primary) {
        egui_color(p.primary_soft)
    } else if color == egui_color(p.success) {
        egui_color(p.success_soft)
    } else if color == egui_color(p.warning) {
        egui_color(p.warning_soft)
    } else if color == egui_color(p.danger) {
        egui_color(p.danger_soft)
    } else {
        egui_color(p.surface)
    }
}
pub fn accent_border(color: Color32) -> Color32 {
    let p = palette();
    if color == egui_color(p.primary) {
        egui_color(p.primary_border)
    } else if color == egui_color(p.success) {
        egui_color(p.success_border)
    } else if color == egui_color(p.warning) {
        egui_color(p.warning_border)
    } else if color == egui_color(p.danger) {
        egui_color(p.danger_border)
    } else {
        egui_color(p.border)
    }
}
pub fn transparent() -> Color32 {
    Color32::TRANSPARENT
}

pub fn notification_text() -> Color32 {
    egui_color(palette().notification_text)
}

pub fn list_text() -> Color32 {
    egui_color(palette().list_text)
}

pub fn text_for(mode: ThemeMode) -> Color32 {
    egui_color(palette_for(mode).text)
}

pub fn notification_text_for(mode: ThemeMode) -> Color32 {
    egui_color(palette_for(mode).notification_text)
}

pub fn list_text_for(mode: ThemeMode) -> Color32 {
    egui_color(palette_for(mode).list_text)
}

pub fn markdown_style(mode: ThemeMode) -> Style {
    let mut style = style(mode);
    let p = palette_for(mode);

    style.text_styles = markdown_text_styles();
    style.wrap_mode = Some(egui::TextWrapMode::Wrap);
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(6.0, 4.0);
    style.visuals.override_text_color = None;
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, egui_color(p.markdown_text));
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, egui_color(p.markdown_text));
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, egui_color(p.markdown_heading));
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0, egui_color(p.markdown_heading));
    style.visuals.hyperlink_color = egui_color(p.markdown_link);
    style.visuals.faint_bg_color = egui_color(p.surface);
    style.visuals.extreme_bg_color = egui_color(p.code_bg);
    style.visuals.code.bg_color = egui_color(p.code_bg);
    style.visuals.selection.bg_fill = egui_color(p.primary_soft);
    style.visuals.selection.stroke = Stroke::new(1.0, egui_color(p.primary));
    style
}

/// 返回 Markdown 预览专用字号：正文挂比例字体链，代码挂 terminal 等宽链。
fn markdown_text_styles() -> BTreeMap<TextStyle, FontId> {
    [
        (
            TextStyle::Heading,
            FontId::new(20.0, markdown_body_font_family()),
        ),
        (
            TextStyle::Name("Title".into()),
            FontId::new(17.0, editor_system_font_family()),
        ),
        (
            TextStyle::Body,
            FontId::new(13.0, editor_system_font_family()),
        ),
        (
            TextStyle::Button,
            FontId::new(13.0, editor_system_font_family()),
        ),
        (
            TextStyle::Small,
            FontId::new(11.0, editor_system_font_family()),
        ),
        (
            TextStyle::Monospace,
            FontId::new(12.0, markdown_monospace_font_family()),
        ),
    ]
    .into()
}

fn style(mode: ThemeMode) -> Style {
    let mut style = Style::default();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.indent = 16.0;
    style.spacing.interact_size = Vec2::new(0.0, 32.0);
    style.spacing.window_margin = Margin::same(12);

    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(20.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Name("Title".into()),
            FontId::new(17.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        ),
    ]
    .into();

    style.visuals = visuals(mode);
    style
}

fn visuals(mode: ThemeMode) -> Visuals {
    let p = palette_for(mode);
    let mut visuals = match mode {
        ThemeMode::Light => Visuals::light(),
        ThemeMode::Dark => Visuals::dark(),
    };
    visuals.window_fill = egui_color(p.bg);
    visuals.panel_fill = egui_color(p.bg);
    visuals.faint_bg_color = egui_color(p.surface);
    visuals.extreme_bg_color = egui_color(p.surface);
    visuals.code.bg_color = egui_color(p.code_bg);
    visuals.override_text_color = Some(egui_color(p.text));
    visuals.widgets.noninteractive.bg_fill = egui_color(p.bg);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, egui_color(p.border));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, egui_color(p.text));
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.widgets.inactive.bg_fill = egui_color(p.surface_elevated);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, egui_color(p.border));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, egui_color(p.text));
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);
    visuals.widgets.hovered.bg_fill = egui_color(p.hover);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, egui_color(p.border));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, egui_color(p.text));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);
    visuals.widgets.active.bg_fill = egui_color(p.primary_soft);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, egui_color(p.primary));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, egui_color(p.primary));
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);
    visuals.selection.bg_fill = egui_color(p.primary_soft);
    visuals.selection.stroke = Stroke::new(1.0, egui_color(p.primary));
    visuals.hyperlink_color = egui_color(p.markdown_link);
    visuals.warn_fg_color = egui_color(p.warning);
    visuals.error_fg_color = egui_color(p.danger);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_stroke = Stroke::new(1.0, egui_color(p.border));
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);
    visuals
}

#[cfg(test)]
#[path = "theme_test.rs"]
mod theme_test;

use gsdv_core::workspace::palette::{self as colors, DARK, LIGHT, palette, palette_for};
pub use gsdv_core::workspace::palette::{RADIUS_LG, RADIUS_MD, RADIUS_SM, current_mode};
const MARKDOWN_STRONG_FAMILY: &str = "gsdv_markdown_strong";
const MARKDOWN_STRONG_MONO_FAMILY: &str = "gsdv_markdown_strong_mono";
const AGENT_SYSTEM_FAMILY: &str = "gsdv_agent_system";
const TERMINAL_SYSTEM_FAMILY: &str = "gsdv_terminal_system";
const EDITOR_SYSTEM_FAMILY: &str = "gsdv_editor_system";
const MARKDOWN_BODY_FAMILY: &str = "gsdv_markdown_body";

/// Convert the shared sRGB token to an egui paint color, e.g. red → Color32::RED.
pub(super) fn egui_color(value: colors::Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(value.r(), value.g(), value.b(), value.a())
}

/// bg color for desktop painting.
pub fn bg() -> Color32 {
    egui_color(colors::bg())
}

/// surface color for desktop painting.
pub fn surface() -> Color32 {
    egui_color(colors::surface())
}

/// text color for desktop painting.
pub fn text() -> Color32 {
    egui_color(colors::text())
}

/// muted color for desktop painting.
pub fn muted() -> Color32 {
    egui_color(colors::muted())
}

/// primary color for desktop painting.
pub fn primary() -> Color32 {
    egui_color(colors::primary())
}

/// success color for desktop painting.
pub fn success() -> Color32 {
    egui_color(colors::success())
}

/// warning color for desktop painting.
pub fn warning() -> Color32 {
    egui_color(colors::warning())
}

/// danger color for desktop painting.
pub fn danger() -> Color32 {
    egui_color(colors::danger())
}

/// hover color for desktop painting.
pub fn hover() -> Color32 {
    egui_color(colors::hover())
}

/// terminal bright white color for desktop painting.
pub fn terminal_bright_white() -> Color32 {
    egui_color(colors::terminal_bright_white())
}

/// markdown text color for desktop painting.
pub fn markdown_text() -> Color32 {
    egui_color(colors::markdown_text())
}

/// bg for color for desktop painting.
pub fn bg_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::bg_for(mode))
}

/// muted for color for desktop painting.
pub fn muted_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::muted_for(mode))
}

/// primary for color for desktop painting.
pub fn primary_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::primary_for(mode))
}

/// success for color for desktop painting.
pub fn success_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::success_for(mode))
}

/// warning for color for desktop painting.
pub fn warning_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::warning_for(mode))
}

/// danger for color for desktop painting.
pub fn danger_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::danger_for(mode))
}

/// terminal bright white for color for desktop painting.
pub fn terminal_bright_white_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::terminal_bright_white_for(mode))
}

/// terminal text for color for desktop painting.
pub fn terminal_text_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::terminal_text_for(mode))
}

/// terminal white for color for desktop painting.
pub fn terminal_white_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::terminal_white_for(mode))
}

/// markdown text for color for desktop painting.
pub fn markdown_text_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::markdown_text_for(mode))
}
