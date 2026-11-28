use std::{cell::Cell, env, fs, path::Path, rc::Rc};

use egui::{Color32, Event, Modifiers, PointerButton, Pos2, Rect, Role, Ui, vec2};
use egui_antd::BreadcrumbEvent;
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

#[allow(dead_code)]
#[path = "../gallery/demos/nav_interaction_examples.rs"]
mod interactions;
#[path = "../gallery/demos/nav_style_examples.rs"]
mod styles;

/// Mount the real gallery example. Example: centered tabs use the 680-point viewport.
fn harness(draw: impl Fn(&mut Ui) + 'static) -> Harness<'static> {
    let mut gui = Harness::builder()
        .with_size([680.0, 540.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .with_render_cursor(false)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .build_ui(move |ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            draw(ui);
        });
    gui.run_steps(6);
    gui
}

/// Save the real WGPU render. Example: Tabs draws its centered active state into its own directory.
fn capture(gui: &mut Harness<'_>, component: &str, state: &str) -> image::RgbaImage {
    let rendered = gui.render().expect("render navigation example");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let dir = Path::new(&root).join(component);
        fs::create_dir_all(&dir).expect("screenshot directory");
        let path = dir.join(format!("native-official-{state}.png"));
        let pending = path.with_extension("png.part");
        rendered
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("write snapshot");
        fs::rename(pending, path).expect("publish screenshot");
    }
    rendered
}

/// Send a wheel event inside a scroll target. Example: -120 moves into the document.
fn wheel(gui: &mut Harness<'_>, x: f32, y: f32, dy: f32) {
    gui.hover_at(Pos2::new(x, y));
    gui.run_steps(2);
    gui.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    gui.run_steps(16);
}

/// Send a primary pointer packet. Example: hold down to select a span.
fn pointer(gui: &mut Harness<'_>, pos: Pos2, pressed: bool) {
    gui.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    gui.run_steps(3);
}

/// Activate a link with real pointer packets. Example: clicking Part 2 moves its document.
fn click_at_label(gui: &mut Harness<'_>, label: &str) {
    let center = gui.get_by_label(label).rect().center();
    gui.hover_at(center);
    gui.run_steps(2);
    pointer(gui, center, true);
    pointer(gui, center, false);
}

/// Retain the selected placement as a layout narrows. Example: Tab 2 focuses in the left rail at 390 points.
#[test]
fn official_tabs_keep_side_placement_and_focus_at_mobile_width() {
    let mut gui = harness(interactions::tabs_placement_sample);
    let wide = gui.get_by_role_and_label(Role::Tab, "Tab 1").rect();
    let panel = gui.get_by_label("Content of Tab 1").rect();
    assert!(wide.right() < panel.left());
    gui.set_size(vec2(390.0, 540.0));
    gui.run_steps(8);
    let first = gui.get_by_role_and_label(Role::Tab, "Tab 1").rect();
    let second = gui.get_by_role_and_label(Role::Tab, "Tab 2").rect();
    assert!((first.left() - second.left()).abs() < 1.0 && first.bottom() < second.top());
    click_at_label(&mut gui, "Tab 2");
    let tab = gui.get_by_role_and_label(Role::Tab, "Tab 2");
    assert!(tab.is_focused());
    assert_eq!(tab.accesskit_node().is_selected(), Some(true));
    assert!(tab.rect().right() < gui.get_by_label("Content of Tab 2").rect().left());
    capture(&mut gui, "tabs", "placement-mobile-start");
}

/// Preserve selected items and inline expansion across the official Menu mode and theme switches.
#[test]
fn official_menu_switch_mode_restores_inline_expansion_and_selection() {
    let mut gui = harness(interactions::menu_mode_sample);
    let initial = gui.get_by_label("Option 3").rect();
    click_at_label(&mut gui, "Change Style");
    assert_eq!(gui.get_by_label("Option 3").rect(), initial);
    let dark = capture(&mut gui, "menu", "switch-mode-inline-dark");
    let background = gui.get_by_label("Navigation One").rect().left_center() - vec2(2.0, 0.0);
    assert_eq!(
        dark.get_pixel(background.x as u32, background.y as u32).0,
        [0, 21, 41, 255]
    );

    click_at_label(&mut gui, "Change Mode");
    assert!(gui.query_by_label("Option 3").is_none());
    let branch = gui
        .get_all_by_role_and_label(Role::MenuItem, "Navigation Two")
        .find(|row| row.accesskit_node().data().is_expanded().is_some())
        .expect("submenu title")
        .rect();
    gui.hover_at(branch.center());
    gui.run_steps(20);
    let popup_item = gui.get_by_label("Option 3").rect();
    assert!(popup_item.left() > branch.right());
    capture(&mut gui, "menu", "switch-mode-floating-dark");
    click_at_label(&mut gui, "Option 4");
    assert!(gui.query_by_label("Option 4").is_none());

    click_at_label(&mut gui, "Change Mode");
    assert_eq!(gui.get_by_label("Option 3").rect(), initial);
    assert_eq!(
        gui.get_by_label("Option 4").accesskit_node().is_selected(),
        Some(true)
    );
    click_at_label(&mut gui, "Change Style");
    assert_eq!(
        gui.get_by_label("Option 4").accesskit_node().is_selected(),
        Some(true)
    );
    let light = capture(&mut gui, "menu", "switch-mode-restored-light");
    assert_eq!(
        light.get_pixel(background.x as u32, background.y as u32).0,
        [255, 255, 255, 255]
    );
}

/// Click two links and measure their document targets against the fixed block. Example: Part 3 starts at the block's lower edge.
#[test]
fn official_anchor_target_offset_keeps_heading_below_fixed_block() {
    let layout = Rc::new(Cell::new((Rect::NOTHING, [Rect::NOTHING; 3])));
    let observed = Rc::clone(&layout);
    let viewport_height = Rc::new(Cell::new(0.0));
    let observed_height = Rc::clone(&viewport_height);
    let mut gui = harness(move |ui| {
        observed_height.set(ui.available_height());
        observed.set(interactions::offset_anchor(ui));
    });
    let (header, sections) = layout.get();
    assert!((header.height() - viewport_height.get() * 0.3).abs() < 1.0);
    assert!((sections[0].top() - header.bottom()).abs() < 1.0);
    for (index, label) in [(1, "Part 2"), (2, "Part 3")] {
        let center = gui.get_by_role_and_label(Role::Link, label).rect().center();
        gui.hover_at(center);
        gui.run_steps(2);
        pointer(&mut gui, center, true);
        pointer(&mut gui, center, false);
        gui.run_steps(10);
        let (header, sections) = layout.get();
        assert!(
            (sections[index].top() - header.bottom()).abs() < 1.0,
            "{header:?} {sections:?}"
        );
    }
    capture(&mut gui, "anchor", "target-offset-third");
}

/// Check text and link semantics of both default trails. Example: the literal :id becomes a clickable 1.
#[test]
fn official_breadcrumb_default_and_params_keep_links_and_text() {
    let mut basic = harness(|ui| {
        interactions::breadcrumb_sample(ui, false);
    });
    let home = basic.get_by_role_and_label(Role::Label, "Home").rect();
    let center = basic
        .get_by_role_and_label(Role::Link, "Application Center")
        .rect();
    let list = basic
        .get_by_role_and_label(Role::Link, "Application List")
        .rect();
    let current = basic
        .get_by_role_and_label(Role::Label, "An Application")
        .rect();
    assert!(
        home.right() < center.left()
            && center.right() < list.left()
            && list.right() < current.left()
    );
    capture(&mut basic, "breadcrumb", "basic-default");

    let activation = Rc::new(Cell::new(None));
    let observed = Rc::clone(&activation);
    let mut params = harness(move |ui| {
        if let Some(BreadcrumbEvent::Page { index, href }) =
            interactions::breadcrumb_sample(ui, true)
        {
            observed.set(Some((index, href)));
        }
    });
    params.get_by_role_and_label(Role::Label, "Users");
    let link = params
        .get_by_role_and_label(Role::Link, "1")
        .rect()
        .center();
    params.hover_at(link);
    params.run_steps(2);
    capture(&mut params, "breadcrumb", "params-link");
    pointer(&mut params, link, true);
    pointer(&mut params, link, false);
    assert_eq!(activation.get(), Some((1, Some(""))));
}

/// Center a strip, switch an image-labelled tab, and reuse the default bar inside a sticky viewport.
#[test]
fn official_tabs_center_icon_and_sticky_bar_switch_the_panel() {
    let mut centered = harness(|ui| styles::tabs_case(ui, 1));
    assert!(
        (centered
            .get_by_role_and_label(Role::Tab, "Tab 2")
            .rect()
            .center()
            .x
            - 340.0)
            .abs()
            < 8.0
    );
    centered.get_by_role_and_label(Role::Tab, "Tab 2").click();
    centered.run_steps(9);
    centered.get_by_value("Content of Tab Pane 2");
    capture(&mut centered, "tabs", "centered-second");
    let mut icons = harness(|ui| styles::tabs_case(ui, 2));
    icons.get_by_role_and_label(Role::Tab, "Tab 3").click();
    icons.run_steps(9);
    icons.get_by_value("Tab 3");
    capture(&mut icons, "tabs", "icons-third");
    let mut sticky = harness(|ui| styles::tabs_case(ui, 3));
    let start = sticky
        .get_by_role_and_label(Role::Tab, "Tab 2")
        .rect()
        .top();
    wheel(&mut sticky, 250.0, 100.0, -160.0);
    let stuck = sticky
        .get_by_role_and_label(Role::Tab, "Tab 2")
        .rect()
        .top();
    assert!(
        stuck < start && (stuck - 64.0).abs() < 20.0,
        "{start} {stuck}"
    );
    sticky.get_by_role_and_label(Role::Tab, "Tab 2").click();
    sticky.run_steps(8);
    capture(&mut sticky, "tabs", "sticky-bar-selected");
}

/// Confirm that both styled roots and the controlled tab panel render through the same gallery APIs.
#[test]
fn official_steps_tabs_and_breadcrumb_styles() {
    let mut steps = harness(styles::steps_styles);
    capture(&mut steps, "steps", "semantic-styles");
    let mut tabs = harness(|ui| styles::tabs_case(ui, 4));
    tabs.get_all_by_role_and_label(Role::Tab, "Tab 2")
        .next()
        .unwrap()
        .click();
    tabs.run_steps(7);
    tabs.get_by_value("Content of Tab Pane 2");
    capture(&mut tabs, "tabs", "semantic-styles");
    let mut crumbs = harness(styles::breadcrumb_styles);
    assert_eq!(
        crumbs
            .get_all_by_role_and_label(Role::Link, "Component")
            .count(),
        2
    );
    capture(&mut crumbs, "breadcrumb", "semantic-styles");
}

/// Open a root sibling and keep only its descendants. Example: Submenu under Navigation Two closes after opening One.
#[test]
fn official_menu_accordion_and_custom_surfaces() {
    let mut current = harness(|ui| styles::menu_cases(ui, false));
    current.get_by_label("Submenu");
    assert_eq!(current.get_all_by_label("Option 1").count(), 2);
    capture(&mut current, "menu", "sider-current-initial");
    current.get_by_label("Navigation One").click();
    current.run_steps(8);
    current.get_by_label("Option 1");
    assert!(current.query_by_label("Submenu").is_none());
    capture(&mut current, "menu", "sider-current-replaced");
    let mut styled = harness(|ui| styles::menu_cases(ui, true));
    styled
        .get_all_by_label("Navigation One")
        .last()
        .unwrap()
        .click();
    styled.run_steps(8);
    styled.get_by_label("Option 1");
    capture(&mut styled, "menu", "semantic-styles");
}

/// Preserve the custom highlight and replace the current route history on selecting each new Anchor.
#[test]
fn official_anchor_highlight_replace_and_style() {
    let mut fixed = harness(interactions::fixed_anchor);
    fixed.get_by_label("API").click();
    fixed.run_steps(8);
    capture(&mut fixed, "anchor", "custom-highlight");
    for styled in [false, true] {
        let mut document = harness(move |ui| {
            interactions::replacing_anchor(ui, styled);
            let [previous, current] =
                interactions::anchor_history(ui, styled).expect("host history");
            egui_antd::typography(
                ui,
                egui_antd::TextKind::Body,
                format!("{previous} to {current}"),
            );
        });
        let part2 = document.get_by_label("Part 2").rect();
        assert!(part2.is_positive() && part2.right() < 680.0, "{part2:?}");
        click_at_label(&mut document, "Part 2");
        document.run_steps(8);
        document.get_by_value("#overview to #part-2");
        capture(
            &mut document,
            "anchor",
            if styled {
                "semantic-styles"
            } else {
                "replace-history"
            },
        );
        click_at_label(&mut document, "Part 3");
        document.run_steps(8);
        document.get_by_value("#overview to #part-3");
    }
}

/// Cross the Affix threshold in both directions and pin the other control in an inner target.
#[test]
fn official_affix_threshold_and_target() {
    let mut changes = harness(|ui| {
        let (affixed, count) = interactions::affix_sample(ui, false);
        egui_antd::typography(ui, egui_antd::TextKind::Body, format!("{affixed}/{count}"));
    });
    changes.get_by_value("false/0");
    wheel(&mut changes, 200.0, 140.0, -180.0);
    changes.get_by_value("true/1");
    capture(&mut changes, "affix", "change-affixed");
    wheel(&mut changes, 200.0, 140.0, 240.0);
    changes.get_by_value("false/2");
    capture(&mut changes, "affix", "change-restored");
    let mut target = harness(|ui| {
        interactions::affix_sample(ui, true);
    });
    let label = "Fixed at the top of container";
    let start = target.get_by_label(label).rect();
    wheel(&mut target, 300.0, 60.0, -220.0);
    assert_eq!(target.get_by_label(label).rect(), start);
    capture(&mut target, "affix", "local-scroll-target");
}

/// Activate both official Affix buttons and verify each offset moves only its own pinned edge.
#[test]
fn official_affix_top_and_bottom_offsets_update_independently() {
    let mut gui = harness(interactions::affix_basic);
    let bottom = gui.get_by_label("Affix bottom").rect();
    gui.get_by_label("Affix bottom").click();
    gui.run_steps(6);
    assert_eq!(
        bottom.top() - gui.get_by_label("Affix bottom").rect().top(),
        10.0
    );
    capture(&mut gui, "affix", "dynamic-bottom");
    wheel(&mut gui, 360.0, 190.0, -300.0);
    let top = gui.get_by_label("Affix top").rect();
    gui.get_by_label("Affix top").click();
    gui.run_steps(6);
    assert_eq!(gui.get_by_label("Affix top").rect().top() - top.top(), 10.0);
    capture(&mut gui, "affix", "dynamic-top");
}

/// Keep linked and disabled entries intact, and open the popup from a native text range.
#[test]
fn official_dropdown_items_selection_and_styles() {
    let mut items = harness(interactions::dropdown_items);
    items.get_by_label("Hover me").hover();
    items.run_steps(15);
    items.get_by_label("1st menu item");
    items.get_by_label("3rd menu item (disabled)");
    capture(&mut items, "dropdown", "linked-items");
    let mut selection = harness(interactions::dropdown_selection);
    let from = Pos2::new(33.0, 41.0);
    let to = Pos2::new(185.0, 41.0);
    selection.hover_at(from);
    selection.run_steps(2);
    pointer(&mut selection, from, true);
    selection.hover_at(to);
    selection.run_steps(4);
    pointer(&mut selection, to, false);
    selection.run_steps(16);
    selection.get_by_label("Mask keyword");
    capture(&mut selection, "dropdown", "selected-text-menu");
    selection.get_by_label("Mask keyword").click();
    selection.run_steps(12);
    assert!(selection.query_by_label("Mask keyword").is_none());
    let mut style = harness(interactions::dropdown_styles);
    style.get_by_label("Object Style").hover();
    style.run_steps(14);
    style.get_by_label("Settings");
    capture(&mut style, "dropdown", "semantic-object");
    style.hover_at(Pos2::new(650.0, 480.0));
    style.run_steps(15);
    click_at_label(&mut style, "Function Style");
    style.run_steps(18);
    style.get_by_label("Settings");
    capture(&mut style, "dropdown", "semantic-function");
}
