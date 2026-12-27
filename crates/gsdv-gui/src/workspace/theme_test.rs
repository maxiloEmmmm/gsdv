use super::*;
use gsdv_core::workspace::palette::DARK;

#[test]
fn configure_defaults_to_dark_mode() {
    egui::__run_test_ctx(|ctx| {
        configure(ctx);
        assert_eq!(current_mode(), ThemeMode::Dark);
        assert!(ctx.global_style().visuals.dark_mode);
    });
}

#[test]
fn markdown_style_uses_colored_dark_tokens() {
    let style = markdown_style(ThemeMode::Dark);

    assert!(style.visuals.dark_mode);
    assert_eq!(style.wrap_mode, Some(egui::TextWrapMode::Wrap));
    assert_eq!(
        style.visuals.hyperlink_color,
        egui_color(DARK.markdown_link)
    );
    assert_eq!(style.visuals.code.bg_color, egui_color(DARK.code_bg));
    assert_eq!(
        style.visuals.widgets.active.fg_stroke.color,
        egui_color(DARK.markdown_heading)
    );
}

#[test]
fn dark_terminal_and_notification_text_avoid_pure_white() {
    assert_ne!(
        egui_color(colors::terminal_text_for(ThemeMode::Dark)),
        Color32::WHITE
    );
    assert_ne!(
        egui_color(colors::terminal_white_for(ThemeMode::Dark)),
        Color32::WHITE
    );
    assert_ne!(
        egui_color(colors::terminal_bright_white_for(ThemeMode::Dark)),
        Color32::WHITE
    );
    assert_ne!(
        egui_color(palette_for(ThemeMode::Dark).notification_text),
        Color32::WHITE
    );
    assert_ne!(markdown_text_for(ThemeMode::Dark), Color32::WHITE);
    assert!(
        egui_color(colors::terminal_bright_white_for(ThemeMode::Dark)).r()
            > egui_color(colors::terminal_white_for(ThemeMode::Dark)).r()
    );
    assert!(
        text_for(ThemeMode::Dark).r()
            > egui_color(palette_for(ThemeMode::Dark).notification_text).r()
    );
}

#[test]
fn configure_registers_markdown_strong_font_families() {
    let ctx = egui::Context::default();
    configure(&ctx);

    let mut output = ctx.run_pass(Default::default(), |ctx| {
        let families = ctx.fonts(|fonts| fonts.families());
        assert!(families.contains(&markdown_strong_font_family()));
        assert!(families.contains(&markdown_strong_monospace_font_family()));
    });
    output.textures_delta.clear();
}

#[test]
fn surface_system_font_uses_selected_primary_only() {
    let mut fonts = FontDefinitions::default();
    let mut registered_system_fonts = BTreeMap::new();
    let path = Path::new("src/workspace/theme_test.rs");

    register_surface_font_family(
        &mut fonts,
        agent_system_font_family(),
        FontFamilySetting::System,
        "primary",
        Some(path),
        "fallback",
        None,
        &mut registered_system_fonts,
    );

    let family_fonts = fonts
        .families
        .get(&agent_system_font_family())
        .expect("agent family is registered");
    assert_eq!(family_fonts.first().map(String::as_str), Some("primary"));
    assert_eq!(family_fonts.len(), 1);
}

/// Covers reuse of large font files across custom surface families.
#[test]
fn system_font_registration_reuses_existing_path_entry() {
    let mut fonts = FontDefinitions::default();
    let mut registered_system_fonts = BTreeMap::new();
    let path = Path::new("src/workspace/theme_test.rs");

    register_surface_font_family(
        &mut fonts,
        agent_system_font_family(),
        FontFamilySetting::System,
        "primary",
        Some(path),
        "fallback",
        None,
        &mut registered_system_fonts,
    );
    register_surface_font_family(
        &mut fonts,
        terminal_system_font_family(),
        FontFamilySetting::System,
        "same-primary",
        Some(path),
        "same-fallback",
        None,
        &mut registered_system_fonts,
    );

    assert!(fonts.font_data.contains_key("primary"));
    assert!(!fonts.font_data.contains_key("same-primary"));
    let terminal_fonts = fonts
        .families
        .get(&terminal_system_font_family())
        .expect("terminal family is registered");
    assert_eq!(terminal_fonts.first().map(String::as_str), Some("primary"));
}

#[test]
fn surface_system_font_inserts_selected_fallback_after_primary() {
    let mut fonts = FontDefinitions::default();
    let mut registered_system_fonts = BTreeMap::new();
    let primary = Path::new("src/workspace/theme_test.rs");
    let fallback = Path::new("Cargo.toml");

    register_surface_font_family(
        &mut fonts,
        agent_system_font_family(),
        FontFamilySetting::System,
        "primary",
        Some(primary),
        "fallback",
        Some(fallback),
        &mut registered_system_fonts,
    );

    let family_fonts = fonts
        .families
        .get(&agent_system_font_family())
        .expect("agent family is registered");
    assert_eq!(family_fonts.first().map(String::as_str), Some("primary"));
    assert_eq!(family_fonts.get(1).map(String::as_str), Some("fallback"));
}

/// Markdown 正文族以比例 UI 字体打头（不是 editor 的等宽代码字体）；粗体族在系统有中文粗体时以粗体打头，
/// 正文的字体垫在后面。
#[test]
fn markdown_body_family_leads_with_proportional_ui_font() {
    let fonts = build_font_definitions(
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
    let first = |family: FontFamily| fonts.families[&family].first().cloned();
    let proportional = first(FontFamily::Proportional);
    assert!(proportional.is_some());
    assert_eq!(first(markdown_body_font_family()), proportional);
    let strong = &fonts.families[&markdown_strong_font_family()];
    let has_bold = crate::workspace::bold_fonts::installed().chinese.is_some();
    assert_eq!(strong.first() != proportional.as_ref(), has_bold);
    assert_eq!(has_bold, fonts.font_data.contains_key("gsdv_bold_chinese"));
    assert!(strong.ends_with(&fonts.families[&markdown_body_font_family()]));
    assert_ne!(
        first(markdown_body_font_family()),
        first(editor_system_font_family())
    );
    assert_ne!(
        first(markdown_monospace_font_family()),
        first(markdown_body_font_family())
    );
}
