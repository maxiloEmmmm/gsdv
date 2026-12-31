use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    Style, TextStyle, Vec2, Visuals,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
    let first = |family: FontFamily| fonts.families.get(&family).and_then(|chain| chain.first());
    let synthetic = first(markdown_strong_font_family()) == first(markdown_body_font_family());
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(SYNTHETIC_STRONG), synthetic));
    super::ui_fonts::apply(ctx, fonts);
}

/// The window may be on a screen of another density now; called once per frame.
pub(super) fn follow_screen(ctx: &egui::Context) {
    super::ui_fonts::follow_screen(ctx);
}

/// Where the context keeps whether strong text has no bold face.
const SYNTHETIC_STRONG: &str = "synthetic-strong-text";

/// Whether the system has no bold face with Chinese, so strong text is drawn in the regular one twice.
/// Example: macOS with Hiragino Sans GB -> false; a Linux without any CJK bold -> true.
pub fn strong_is_synthetic(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(egui::Id::unique(SYNTHETIC_STRONG)))
        .unwrap_or(false)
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
    let fonts = build_font_definitions(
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
    );
    apply_runtime_font_definitions(ctx, fonts);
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

    if let Some(latin) = super::ui_fonts::latin() {
        // egui's own proportional font is a light one; it stays behind for what this one lacks.
        fonts.font_data.insert("gsdv_ui".to_owned(), latin);
        let family = fonts.families.entry(FontFamily::Proportional).or_default();
        family.insert(0, "gsdv_ui".to_owned());
    }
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
    // Code in Markdown stands among other text, not in cells.
    let code = base_family_fonts(&fonts, terminal_system_font_family());
    fonts
        .families
        .insert(markdown_monospace_font_family(), code);
    for family in [agent_system_font_family(), terminal_system_font_family()] {
        widen_chinese(&mut fonts, family, &registered_system_fonts);
    }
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
    let bold = super::bold_fonts::installed();
    register_markdown_strong_family(
        &mut fonts,
        markdown_body_font_family(),
        markdown_strong_font_family(),
        ("gsdv_bold_latin", bold.latin.as_ref()),
        bold.chinese.as_ref(),
    );
    register_markdown_strong_family(
        &mut fonts,
        markdown_monospace_font_family(),
        markdown_strong_monospace_font_family(),
        ("gsdv_bold_code", bold.code.as_ref()),
        bold.chinese.as_ref(),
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
    let font_data = FontData::from_blob(map_font_file(path)?, face_index);
    // A variable font starts at its thinnest: Noto Sans CJK's file at weight 100.
    let font_data = super::bold_fonts::at_weight(font_data, super::ui_fonts::REGULAR);
    let font_name = font_name.to_string();
    fonts
        .font_data
        .insert(font_name.clone(), Arc::new(font_data));
    registered_system_fonts.insert(key, font_name.clone());
    Some(font_name)
}

/// Maps a font file instead of reading it: only the pages egui touches take memory, and the
/// system can drop them again. Example: a 56 MB STHeiti Light.ttc -> its bytes, no copy; a
/// missing or empty file -> None.
pub(super) fn map_font_file(path: &Path) -> Option<egui::epaint::text::Blob> {
    let file = fs::File::open(path).ok()?;
    // SAFETY: the map is read-only; installed font files are replaced by a new file, not
    // rewritten or truncated in place.
    let bytes = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    Some(Arc::new(bytes))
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

/// How much larger Chinese is drawn in a terminal than Latin letters. It takes two cells there, 1.2
/// em of a usual code font, so at its own size every character has a gap of a fifth beside it.
const CELLS_SCALE: f32 = 1.15;

/// Put a larger copy of the fallback of `family` in its place, for a grid of cells. Example: [Hack,
/// CJK] -> [Hack, CJK at 1.15].
fn widen_chinese(
    fonts: &mut FontDefinitions,
    family: FontFamily,
    system_fonts: &BTreeMap<(PathBuf, u32), String>,
) {
    let Some(chain) = fonts.families.get_mut(&family) else {
        return;
    };
    // The first one is what the user chose for all text.
    for name in chain.iter_mut().skip(1) {
        let Some(data) = fonts.font_data.get(name) else {
            continue;
        };
        if !system_fonts.values().any(|system| system == name) {
            continue;
        }
        let mut data = (**data).clone();
        data.tweak.scale *= CELLS_SCALE;
        *name = format!("{name}_cells");
        fonts.font_data.insert(name.clone(), Arc::new(data));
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

/// Builds a strong family: the bold faces first, the regular chain behind them for what they lack.
/// Without a bold face that has Chinese the family is the regular one, so that no line is half bold.
/// Example: (body chain [Ubuntu, CJK], bold SF and Hiragino W6) -> [SF, Hiragino W6, Ubuntu, CJK].
fn register_markdown_strong_family(
    fonts: &mut FontDefinitions,
    regular_family: FontFamily,
    strong_family: FontFamily,
    (letters_name, letters): (&str, Option<&Arc<FontData>>),
    chinese: Option<&Arc<FontData>>,
) {
    let mut family_fonts = base_family_fonts(fonts, regular_family);
    if let Some(chinese) = chinese {
        let faces = letters.map(|letters| (letters_name, letters));
        let faces = faces.into_iter().chain([("gsdv_bold_chinese", chinese)]);
        for (at, (name, data)) in faces.enumerate() {
            fonts.font_data.insert(name.to_owned(), data.clone());
            family_fonts.insert(at, name.to_owned());
        }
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
    FontFamily::Name(MARKDOWN_MONO_FAMILY.into())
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

/// Sizes of the controls: Ant's compact ones with text a step larger, 12 points are too few on a
/// screen of one pixel per point.
const METRICS: egui_antd::ThemeMetrics = egui_antd::ThemeMetrics {
    font_size: 13.0,
    ..egui_antd::ThemeMetrics::COMPACT
};

pub fn set_mode(ctx: &egui::Context, mode: ThemeMode) {
    colors::set_mode(mode);
    ctx.set_global_style(style(mode));
    // Context-owned popups and child panels share tokens without altering specialist renderers.
    let tokens = match mode {
        ThemeMode::Light => egui_antd::Theme::LIGHT,
        ThemeMode::Dark => egui_antd::Theme::DARK,
    }
    .with_primary_color(egui_color(palette_for(mode).primary))
    // Ant's own muted (#bfbfbf) and warning (#faad14) are below 2:1 on white; text drawn in
    // them (badges, blocked IDs, card details) takes the app's muted and warning tokens.
    .with_status_color(
        egui_antd::Status::Warning,
        egui_color(palette_for(mode).warning),
    );
    // Ant's tertiary text (Typography `Secondary`: the rail's "WORKSPACES", the status bar) at
    // 0.45 reads 3.4:1 in light (#8c8c8c on white) and 4.4:1 in dark (#7e7e7e on #111821).
    // Light 0.58 -> #6b6b6b: 5.3:1 on white, 5.0:1 on #F6F7F9; dark 0.5 -> #8a8a8a: 5.5:1 on
    // #0B1016, 5.2:1 on #111821 (WCAG AA 4.5:1).
    let tertiary_text_opacity = match mode {
        ThemeMode::Light => 0.58,
        ThemeMode::Dark => 0.5,
    };
    let tokens = egui_antd::Theme {
        muted: egui_color(palette_for(mode).muted),
        tertiary_text_opacity,
        ..tokens
    };
    egui_antd::ConfigProvider::new(tokens).install(
        ctx,
        METRICS,
        egui_antd::ComponentTokens {
            // "大纲", not "大 纲": beside labels of other lengths the space reads as a gap.
            button: Some(egui_antd::ButtonTokens {
                auto_insert_space: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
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
/// Message card status of a toast level, e.g. `Error` -> red error icon.
pub fn toast_status(level: gsdv_core::workspace::model::ToastLevel) -> egui_antd::Status {
    use gsdv_core::workspace::model::ToastLevel;
    match level {
        ToastLevel::Info => egui_antd::Status::Info,
        ToastLevel::Success => egui_antd::Status::Success,
        ToastLevel::Warning => egui_antd::Status::Warning,
        ToastLevel::Error => egui_antd::Status::Error,
    }
}

pub fn primary_border() -> Color32 {
    egui_color(palette().primary_border)
}
pub fn danger_soft() -> Color32 {
    egui_color(palette().danger_soft)
}
pub fn danger_border() -> Color32 {
    egui_color(palette().danger_border)
}

pub fn notification_text() -> Color32 {
    egui_color(palette().notification_text)
}

pub fn text_for(mode: ThemeMode) -> Color32 {
    egui_color(palette_for(mode).text)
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
            FontId::new(12.0, editor_system_font_family()),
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
            FontId::new(12.0, FontFamily::Proportional),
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
    // Weak text (read feed rows, landed changes, column headings) is the muted token, not the
    // text at 60% (4.2:1 on white).
    visuals.weak_text_color = Some(egui_color(p.muted));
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

use gsdv_core::workspace::palette::{self as colors, palette, palette_for};
pub use gsdv_core::workspace::palette::{RADIUS_LG, RADIUS_MD, RADIUS_SM, current_mode};
const MARKDOWN_STRONG_FAMILY: &str = "gsdv_markdown_strong";
const MARKDOWN_STRONG_MONO_FAMILY: &str = "gsdv_markdown_strong_mono";
const AGENT_SYSTEM_FAMILY: &str = "gsdv_agent_system";
const TERMINAL_SYSTEM_FAMILY: &str = "gsdv_terminal_system";
const EDITOR_SYSTEM_FAMILY: &str = "gsdv_editor_system";
const MARKDOWN_MONO_FAMILY: &str = "gsdv_markdown_mono";
const MARKDOWN_BODY_FAMILY: &str = "gsdv_markdown_body";

/// Convert the shared sRGB token to an egui paint color, e.g. red → Color32::RED.
pub(super) fn egui_color(value: colors::Rgba) -> Color32 {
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

/// attention color for desktop painting: the fill of what waits for the user.
pub fn attention() -> Color32 {
    egui_color(colors::attention())
}

/// danger color for desktop painting.
pub fn danger() -> Color32 {
    egui_color(colors::danger())
}

/// hover color for desktop painting.
pub fn hover() -> Color32 {
    egui_color(colors::hover())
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

/// warning for color for desktop painting.
pub fn warning_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::warning_for(mode))
}

/// success for color for desktop painting, e.g. inserted text of a track-changes view.
pub fn success_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::success_for(mode))
}

/// danger for color for desktop painting.
pub fn danger_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::danger_for(mode))
}

/// markdown text for color for desktop painting.
pub fn markdown_text_for(mode: ThemeMode) -> Color32 {
    egui_color(colors::markdown_text_for(mode))
}
