use std::{env, fs, path::PathBuf};

use egui::{Color32, Context, Key, Role};
use egui_antd::{
    ButtonColor, ButtonVariant, DropdownItem, DropdownOptions, DropdownSplitOptions,
    DropdownTrigger, Size, dropdown_split,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Exercise separate main and menu actions through pointer and keyboard input. Example: loading blocks Save and leaves Save menu usable.
#[test]
fn split_dropdown_separates_main_loading_and_menu_actions() {
    let mut ui = Harness::builder()
        .with_size([390.0, 270.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_test_fonts)
        .build_ui_state(
            |ui, (loading, disabled, saves, selected)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let (primary, choice) = dropdown_split(
                    ui,
                    "Save",
                    &[
                        DropdownItem::new("Save a copy"),
                        DropdownItem {
                            enabled: false,
                            ..DropdownItem::new("Archive")
                        },
                        DropdownItem::new("Export"),
                    ],
                    DropdownSplitOptions {
                        loading: *loading,
                        disabled: *disabled,
                        dropdown: DropdownOptions {
                            trigger: DropdownTrigger::Click,
                            ..DropdownSplitOptions::default().dropdown
                        },
                        ..Default::default()
                    },
                );
                if primary.clicked() {
                    *saves += 1;
                }
                if let Some(choice) = choice {
                    *selected = Some(choice);
                }
            },
            (false, false, 0_usize, None::<usize>),
        );
    ui.run_steps(3);
    let primary = ui.get_by_role_and_label(Role::Button, "Save");
    let secondary = ui.get_by_role_and_label(Role::Button, "Save menu");
    assert_eq!(primary.rect().right() - secondary.rect().left(), 1.0);
    assert_eq!(primary.rect().height(), secondary.rect().height());
    capture(&mut ui, "70-split-buttons");
    ui.get_by_role_and_label(Role::Button, "Save").click();
    ui.run_steps(3);
    assert_eq!(ui.state().2, 1);
    assert!(ui.query_by_label("Save a copy").is_none());

    ui.state_mut().0 = true;
    ui.run_steps(3);
    let primary = ui.get_by_role_and_label(Role::Button, "Save");
    assert!(primary.accesskit_node().is_disabled());
    primary.click();
    ui.run_steps(3);
    assert_eq!(ui.state().2, 1);
    ui.hover_at(egui::pos2(380.0, 260.0));
    ui.get_by_role_and_label(Role::Button, "Save menu").focus();
    ui.run_steps(2);
    ui.key_press(Key::ArrowDown);
    ui.run_steps(3);
    assert!(ui.get_by_label("Save a copy").is_focused());
    capture(&mut ui, "71-split-loading-menu");
    ui.key_press(Key::ArrowDown);
    ui.run_steps(3);
    assert!(ui.get_by_label("Export").is_focused());
    ui.key_press(Key::Enter);
    ui.run_steps(3);
    assert_eq!(ui.state().3, Some(2));
    assert_eq!(ui.state().2, 1);
    assert!(ui.get_by_label("Save menu").is_focused());

    ui.state_mut().0 = false;
    ui.state_mut().1 = true;
    ui.run_steps(3);
    for label in ["Save", "Save menu"] {
        let button = ui.get_by_role_and_label(Role::Button, label);
        assert!(button.accesskit_node().is_disabled());
        button.click();
        ui.run_steps(3);
    }
    assert_eq!(ui.state().2, 1);
    assert!(ui.query_by_label("Save a copy").is_none());
    capture(&mut ui, "72-split-disabled");
}

/// Keep small primary styling and pointer menu routing independent. Example: menu-only disable still permits Save.
#[test]
fn split_dropdown_default_hover_and_menu_only_disable() {
    let items = [
        DropdownItem::new("Save a copy"),
        DropdownItem {
            enabled: false,
            ..DropdownItem::new("Archive")
        },
        DropdownItem::new("Export"),
    ];
    let mut ui = Harness::builder()
        .with_size([390.0, 270.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_test_fonts)
        .build_ui_state(
            move |ui, (menu_disabled, saves, selected)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let defaults = DropdownSplitOptions::default();
                let (primary, choice) = dropdown_split(
                    ui,
                    "Save",
                    &items,
                    DropdownSplitOptions {
                        size: Some(Size::Small),
                        color: ButtonColor::Primary,
                        variant: ButtonVariant::Solid,
                        dropdown: DropdownOptions {
                            disabled: *menu_disabled,
                            ..defaults.dropdown
                        },
                        ..defaults
                    },
                );
                if primary.clicked() {
                    *saves += 1;
                }
                if let Some(choice) = choice {
                    *selected = Some(choice);
                }
            },
            (false, 0_usize, None::<usize>),
        );
    ui.run_steps(3);
    let trigger = ui.get_by_role_and_label(Role::Button, "Save menu");
    assert_eq!(trigger.rect().size(), egui::vec2(24.0, 24.0));
    assert_eq!(ui.get_by_label("Save").rect().height(), 24.0);
    capture(&mut ui, "76-split-small-primary");

    ui.get_by_label("Save menu").hover();
    ui.run_steps(3);
    capture(&mut ui, "78-split-hover");
    let disabled = ui.get_by_label("Archive");
    assert!(disabled.accesskit_node().is_disabled());
    disabled.click();
    ui.run_steps(3);
    assert_eq!(ui.state().2, None);
    ui.get_by_label("Export").click();
    ui.run_steps(3);
    assert_eq!(ui.state().2, Some(2));
    assert_eq!(ui.state().1, 0);

    ui.get_by_label("Save menu").hover();
    ui.run_steps(3);
    assert!(ui.query_by_label("Export").is_some());
    ui.state_mut().0 = true;
    ui.run_steps(3);
    assert!(ui.query_by_label("Export").is_none());
    ui.get_by_label("Save").click();
    ui.run_steps(3);
    assert_eq!(ui.state().1, 1);
    assert_eq!(ui.state().2, Some(2));
}

/// Align comparison text with the Gallery's platform typography. Example: macOS uses SFNS.
fn configure_test_fonts(ctx: &Context) {
    if cfg!(target_os = "macos")
        && let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf")
    {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        fonts.font_data.insert(
            name.clone(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
        ctx.set_fonts(fonts);
    }
}

/// Save the rendered Dropdown frame outside tracked code. Example: the disabled buttons go in the dropdown folder.
fn capture<State>(harness: &mut Harness<'_, State>, name: &str) {
    let image = harness.render().expect("render split dropdown");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join("dropdown");
        fs::create_dir_all(&directory).expect("create screenshot directory");
        let destination = directory.join(format!("{name}.png"));
        let temporary = destination.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("write screenshot");
        fs::rename(temporary, destination).expect("publish screenshot");
    }
}
