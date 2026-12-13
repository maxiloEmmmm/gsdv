#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{env, fs, path::PathBuf, sync::Arc};

use egui::{Key, Role, pos2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use ui::Gallery;

/// Verify mouse navigation and reveal the resulting panel. Example: tabs Activity → Recent activity.
#[test]
fn navigation_changes_the_active_content() {
    for (slug, action, expected) in [
        ("anchor", "Usage", "Section Usage"),
        ("breadcrumb", "Projects", "Viewing Projects"),
        ("menu", "Activity", "Active item Activity"),
        ("pagination", "Next page", "Page 2 of 9"),
        ("steps", "2. Review", "Current step Review"),
        ("tabs", "Activity", "Recent activity"),
        ("carousel", "Next slide", "Build"),
    ] {
        let mut panel = gallery(slug);
        click(&mut panel, action);
        assert_text(&panel, expected);
        capture(&mut panel, slug, "10-navigated");
    }

    let mut menu = gallery("dropdown");
    click(&mut menu, "Actions");
    assert!(menu.query_by_label("Edit").is_some());
    capture(&mut menu, "dropdown", "10-open");
    menu.key_press(Key::Escape);
    menu.run_steps(3);
    assert!(menu.query_by_label("Edit").is_none());
    click(&mut menu, "Actions");
    click(&mut menu, "Edit");
    assert_text(&menu, "Last action Edit");
    capture(&mut menu, "dropdown", "20-selected");
}

/// Verify the selected result of controls. Example: increasing the input number from 8 to 9.
#[test]
fn controls_update_their_values() {
    for (slug, action, expected) in [
        ("checkbox", "Subscribe to updates", "Subscribed"),
        ("radio", "High", "Priority High"),
        ("switch", "Airplane mode", "Airplane mode on"),
        ("rate", "Rate 4", "Rating 4 of 5"),
        ("segmented", "Week", "Time span Week"),
        ("input-number", "Increase Quantity", "9 items"),
        ("collapse", "Project details", "Owner Ada Chen"),
    ] {
        let mut panel = gallery(slug);
        click(&mut panel, action);
        assert_text(&panel, expected);
        capture(&mut panel, slug, "10-interacted");
    }

    let mut slider = gallery("slider");
    let track = slider.get_by_role_and_label(Role::Slider, "Volume").rect();
    let left = pos2(track.left() + 2.0, track.center().y);
    let right = pos2(track.right() - 3.0, track.center().y);
    slider.hover_at(left);
    slider.step();
    slider.drag_at(left);
    slider.step();
    slider.hover_at(right);
    slider.step();
    slider.drop_at(right);
    slider.run_steps(3);
    assert!(slider.query_all_by_value("Volume 40%").next().is_none());
    capture(&mut slider, "slider", "10-dragged");

    let mut color = gallery("color-picker");
    let before = color.render().expect("render the color picker");
    click(&mut color, "Accent color");
    let opened = color.render().expect("render the color chooser");
    assert_ne!(before, opened);
    capture(&mut color, "color-picker", "10-open");
    click(&mut color, "Hex color");
    color.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    color.get_by_label("Hex color").type_text("FF0000");
    color.run_steps(3);
    click(&mut color, "Color format");
    click(&mut color, "RGB");
    let red = color.get_by_label("Color red");
    assert_eq!(red.value().as_deref(), Some("255"));
    assert_eq!(
        color.get_by_label("Color green").value().as_deref(),
        Some("0")
    );
    click(&mut color, "Color opacity percent");
    color.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    color.get_by_label("Color opacity percent").type_text("50");
    color.run_steps(3);
    click(&mut color, "Color format");
    click(&mut color, "HSB");
    assert_eq!(
        color.get_by_label("Color hue").value().as_deref(),
        Some("0")
    );
    assert_eq!(
        color
            .get_by_label("Color opacity percent")
            .value()
            .as_deref(),
        Some("50")
    );
    capture(&mut color, "color-picker", "15-hsb-and-opacity");
    let area = color.get_by_label("Saturation and brightness").rect();
    let palette = area.center();
    color.hover_at(palette);
    color.step();
    color.drag_at(palette);
    color.step();
    color.drop_at(palette);
    color.run_steps(3);
    assert_eq!(
        color.get_by_label("Color saturation").value().as_deref(),
        Some("50")
    );
    capture(&mut color, "color-picker", "20-selected");
}

/// Drag a range handle past its neighbor and keep moving. Example: 20–60% → 60–75% → 60–90%.
#[test]
fn slider_handles_keep_tracking_after_crossing() {
    let mut panel = gallery("slider");
    let lower = panel
        .get_by_role_and_label(Role::Slider, "Minimum volume")
        .rect()
        .center();
    let upper = panel
        .get_by_role_and_label(Role::Slider, "Maximum volume")
        .rect()
        .center();
    let width_per_percent = (upper.x - lower.x) / 40.0;
    let crossed = pos2(upper.x + 15.0 * width_per_percent, upper.y);
    let farther = pos2(upper.x + 30.0 * width_per_percent, upper.y);

    assert_text(&panel, "Volume range 20–60%");
    panel.hover_at(lower);
    panel.step();
    panel.drag_at(lower);
    panel.step();
    panel.hover_at(crossed);
    panel.step();
    assert_text(&panel, "Volume range 60–75%");
    panel.hover_at(farther);
    panel.step();
    assert_text(&panel, "Volume range 60–90%");
    panel.drop_at(farther);
    panel.run_steps(3);
    assert_text(&panel, "Volume range 60–90%");
    capture(&mut panel, "slider", "20-range-crossed");
}

/// Select only the marked values with the mouse and keyboard. Example: 50% → 75% → 50% → 100%.
#[test]
fn vertical_slider_snaps_to_marks() {
    let mut panel = gallery("slider");
    let slider = panel.get_by_role_and_label(Role::Slider, "Preset level");
    let rect = slider.rect();
    let between_marks = pos2(rect.left() + 12.0, rect.top() + rect.height() * 0.35);

    assert_text(&panel, "Preset level 50%");
    panel.hover_at(between_marks);
    panel.step();
    panel.drag_at(between_marks);
    panel.step();
    panel.drop_at(between_marks);
    panel.run_steps(3);
    assert_text(&panel, "Preset level 75%");
    assert!(
        panel
            .get_by_role_and_label(Role::Slider, "Preset level")
            .is_focused()
    );

    panel.key_press(Key::ArrowDown);
    panel.run_steps(3);
    assert_text(&panel, "Preset level 50%");
    panel.key_press(Key::End);
    panel.run_steps(3);
    assert_text(&panel, "Preset level 100%");
    capture(&mut panel, "slider", "30-vertical-marks");
}

/// Drag the selected track without changing its width. Example: 20–50% → 70–100%.
#[test]
fn draggable_slider_track_preserves_range_width() {
    let mut panel = gallery("slider");
    let start = panel
        .get_by_role_and_label(Role::Slider, "Track start")
        .rect()
        .center();
    let end = panel
        .get_by_role_and_label(Role::Slider, "Track end")
        .rect()
        .center();
    let center = start.lerp(end, 0.5);
    let limit = end + egui::vec2(114.0, 0.0);
    assert_text(&panel, "Draggable track 20–50%");
    panel.hover_at(center);
    panel.step();
    panel.drag_at(center);
    panel.step();
    assert_text(&panel, "Draggable track 20–50%");
    panel.hover_at(limit);
    panel.step();
    panel.drop_at(limit);
    panel.run_steps(3);
    assert_text(&panel, "Draggable track 70–100%");
    capture(&mut panel, "slider", "40-draggable-track");
}

/// Keep a disabled endpoint fixed while editing the other handle with the mouse and keyboard.
#[test]
fn slider_keeps_a_disabled_handle_fixed() {
    let mut panel = gallery("slider");
    let fixed = panel.get_by_role_and_label(Role::Slider, "Fixed start");
    let start = fixed.rect().center();
    assert!(fixed.accesskit_node().is_disabled());
    let end = panel
        .get_by_role_and_label(Role::Slider, "Editable end")
        .rect()
        .center();
    slider_click_at(&mut panel, start);
    panel.run_steps(3);
    assert_text(&panel, "Fixed range 25–65%");
    slider_click_at(&mut panel, end);
    panel.run_steps(3);
    panel.key_press(Key::Home);
    panel.run_steps(3);
    assert_text(&panel, "Fixed range 25–25%");
    panel.key_press(Key::End);
    panel.run_steps(3);
    assert_text(&panel, "Fixed range 25–100%");
    let end = panel
        .get_by_role_and_label(Role::Slider, "Editable end")
        .rect()
        .center();
    panel.hover_at(end);
    panel.run_steps(24);
    panel.get_by_label("100% capacity");
    capture(&mut panel, "slider", "42-disabled-handle-tooltip");
}

/// Send the press and release for a raw slider click, including on disabled handles.
fn slider_click_at(panel: &mut Harness<'_, Gallery>, position: egui::Pos2) {
    panel.hover_at(position);
    panel.step();
    for pressed in [true, false] {
        panel.event(egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        panel.step();
    }
}

/// Verify a custom heading leaves the popup's format menu and keyboard dismissal available.
#[test]
fn color_picker_panel_header_preserves_channel_editing() {
    let mut panel = gallery("color-picker");
    let trigger = "Color picker with heading";
    click(&mut panel, trigger);
    let heading = panel
        .get_by_role_and_label(Role::Label, "Color Picker")
        .rect();
    let plane = panel.get_by_label("Saturation and brightness").rect();
    assert!(plane.top() >= heading.bottom());
    assert!((heading.left() - plane.left()).abs() <= 1.0);
    click(&mut panel, "Color format");
    click(&mut panel, "RGB");
    let green = panel.get_by_label("Color green");
    assert_eq!(green.value().as_deref(), Some("119"));
    panel.get_by_role_and_label(Role::Label, "Color Picker");
    panel.hover_at(pos2(720.0, 580.0));
    panel.run_steps(2);
    capture(&mut panel, "color-picker", "38-custom-panel-header");
    panel.key_press(Key::Escape);
    panel.run_steps(3);
    assert!(panel.query_by_label("Color green").is_none());
    assert!(panel.query_by_label("Saturation and brightness").is_none());
}

/// Select a swatch in the left column and verify that the right column shares its value.
#[test]
fn color_picker_split_panel_shares_the_selected_color() {
    let mut panel = gallery("color-picker");
    click(&mut panel, "Color picker with split panel");
    let preset = panel.get_by_label("Primary palette").rect();
    let plane = panel.get_by_label("Saturation and brightness").rect();
    assert!(preset.right() + 18.0 < plane.left());
    assert!((preset.top() - plane.top()).abs() <= 1.0);
    click(&mut panel, "Warm palette");
    let red = panel.get_by_role_and_label(Role::RadioButton, "#FF4D4F");
    red.focus();
    panel.run_steps(2);
    assert!(
        panel
            .get_by_role_and_label(Role::RadioButton, "#FF4D4F")
            .is_focused()
    );
    panel.key_press(Key::Enter);
    panel.run_steps(3);
    click(&mut panel, "Color format");
    click(&mut panel, "RGB");
    assert_eq!(
        panel.get_by_label("Color red").value().as_deref(),
        Some("255")
    );
    assert_eq!(
        panel.get_by_label("Color green").value().as_deref(),
        Some("77")
    );
    assert_eq!(
        panel.get_by_label("Color blue").value().as_deref(),
        Some("79")
    );
    panel.hover_at(pos2(720.0, 580.0));
    panel.run_steps(2);
    capture(&mut panel, "color-picker", "40-split-panel");
    panel.key_press(Key::Escape);
    panel.run_steps(3);
    assert!(panel.query_by_label("Color blue").is_none());
    assert!(panel.query_by_label("Primary palette").is_none());
}

/// Select a swatch through a newly expanded preset and check the locked RGB editor.
#[test]
fn color_picker_presets_keep_the_configured_format() {
    let mut panel = gallery("color-picker");
    click(&mut panel, "Preset color");
    assert!(panel.query_by_label("Color format").is_none());
    assert!(panel.query_by_label("#FF4D4F").is_none());
    click(&mut panel, "Warm palette");
    let red = panel.get_by_role_and_label(Role::RadioButton, "#FF4D4F");
    assert_eq!(red.rect().width(), 24.0);
    red.click();
    panel.run_steps(3);
    assert_eq!(
        panel.get_by_label("Color red").value().as_deref(),
        Some("255")
    );
    assert_eq!(
        panel.get_by_label("Color green").value().as_deref(),
        Some("77")
    );
    assert_eq!(
        panel.get_by_label("Color blue").value().as_deref(),
        Some("79")
    );
    capture(&mut panel, "color-picker", "25-presets-selected");
}

/// Edit a real gradient in the popup, including insertion, position changes, and deletion.
#[test]
fn color_picker_edits_gradient_stops() {
    let mut panel = gallery("color-picker");
    click(&mut panel, "Gradient color");
    let first = panel
        .get_by_role_and_label(Role::Slider, "Color stop 1")
        .rect()
        .center();
    let last = panel
        .get_by_role_and_label(Role::Slider, "Color stop 2")
        .rect()
        .center();
    slider_click_at(&mut panel, first.lerp(last, 0.5));
    panel.run_steps(3);
    let middle = panel.get_by_role_and_label(Role::Slider, "Color stop 2");
    assert_eq!(middle.rect().center().x, first.lerp(last, 0.5).x);
    assert!(middle.is_focused());
    panel.key_press(Key::ArrowRight);
    panel.run_steps(3);
    assert!(
        panel
            .get_by_role_and_label(Role::Slider, "Color stop 2")
            .rect()
            .center()
            .x
            > middle_point(first, last)
    );
    capture(&mut panel, "color-picker", "30-gradient-three-stops");
    panel.key_press(Key::Delete);
    panel.run_steps(3);
    assert!(panel.query_by_label("Color stop 3").is_none());
    panel.key_press(Key::Delete);
    panel.run_steps(3);
    panel.get_by_role_and_label(Role::Slider, "Color stop 2");
}

/// Switch color modes, restore the previous gradient, and select a fresh color after clearing.
#[test]
fn color_picker_switches_modes_and_clears_the_value() {
    let mut panel = gallery("color-picker");
    click(&mut panel, "Switch color mode");
    let first = panel
        .get_by_role_and_label(Role::Slider, "Color stop 1")
        .rect()
        .center();
    let last = panel
        .get_by_role_and_label(Role::Slider, "Color stop 2")
        .rect()
        .center();
    slider_click_at(&mut panel, first.lerp(last, 0.5));
    panel.run_steps(3);
    click(&mut panel, "Single");
    assert!(panel.query_by_label("Color stop 3").is_none());
    click(&mut panel, "Gradient");
    panel.get_by_role_and_label(Role::Slider, "Color stop 3");
    capture(&mut panel, "color-picker", "32-mode-restored");
    click(&mut panel, "Clear color");
    assert!(panel.query_by_label("Color stop 1").is_none());
    assert!(
        panel
            .get_by_label("Clear color")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut panel, "color-picker", "34-cleared");
    let picker = panel.get_by_label("Saturation and brightness").rect();
    slider_click_at(&mut panel, picker.center());
    panel.run_steps(3);
    assert!(
        !panel
            .get_by_label("Clear color")
            .accesskit_node()
            .is_disabled()
    );
}

/// Hover between the trigger, panel and detached format list, then dismiss and reenter.
#[test]
fn color_picker_hover_preserves_nested_interactions() {
    let mut panel = gallery_with_step("color-picker", 1.0 / 60.0);
    let anchor = panel.get_by_label("Hover color").rect();
    panel.event(egui::Event::PointerMoved(anchor.center()));
    panel.run_steps(2);
    assert!(panel.query_by_label("Color format").is_none());
    panel.run_steps(8);
    let plane = panel.get_by_label("Saturation and brightness").rect();
    panel.event(egui::Event::PointerMoved(pos2(
        anchor.center().x,
        anchor.bottom() + 2.0,
    )));
    panel.run_steps(3);
    panel.event(egui::Event::PointerMoved(plane.center()));
    panel.run_steps(8);
    click(&mut panel, "Color format");
    let rgb = panel.get_by_label("RGB").rect().center();
    panel.event(egui::Event::PointerMoved(rgb));
    panel.run_steps(8);
    capture(&mut panel, "color-picker", "36-hover-format-menu");
    click(&mut panel, "RGB");
    panel.get_by_label("Color red");
    panel.event(egui::Event::PointerMoved(plane.center()));
    panel.run_steps(2);
    panel.event(egui::Event::PointerMoved(pos2(720.0, 580.0)));
    panel.run_steps(2);
    panel.get_by_label("Color red");
    panel.run_steps(8);
    assert!(panel.query_by_label("Color red").is_none());

    panel.event(egui::Event::PointerMoved(anchor.center()));
    panel.run_steps(8);
    panel.get_by_label("Color red");
    panel.key_press(Key::Escape);
    panel.run_steps(10);
    assert!(panel.query_by_label("Color red").is_none());
    panel.event(egui::Event::PointerMoved(pos2(720.0, 580.0)));
    panel.run_steps(2);
    panel.event(egui::Event::PointerMoved(anchor.center()));
    panel.run_steps(8);
    panel.get_by_label("Color red");
}

/// Return the midpoint used to click the center of the gradient.
fn middle_point(first: egui::Pos2, last: egui::Pos2) -> f32 {
    first.lerp(last, 0.5).x
}

/// Verify keyboard completion and option picking. Example: Be, Down, Enter → Berlin.
#[test]
fn text_suggestions_and_select_accept_an_option() {
    let mut select = gallery("select");
    click(&mut select, "Region");
    capture(&mut select, "select", "10-open");
    click(&mut select, "North America");
    assert_text(&select, "No region selected");
    // Egui can close the combo popup on a click even if the option is disabled.
    if select.query_by_label("Europe").is_none() {
        click(&mut select, "Region");
    }
    click(&mut select, "Europe");
    assert_text(&select, "Selected Europe");
    capture(&mut select, "select", "20-selected");

    let mut completion = gallery("auto-complete");
    click(&mut completion, "City");
    completion.get_by_label("City").type_text("Be");
    completion.run_steps(3);
    assert!(completion.query_by_label("Berlin").is_some());
    capture(&mut completion, "auto-complete", "10-suggestions");
    completion.key_press(Key::ArrowDown);
    completion.key_press(Key::Enter);
    completion.run_steps(3);
    assert_text(&completion, "Entered city Berlin");
    assert!(completion.get_by_label("City").is_focused());
    capture(&mut completion, "auto-complete", "20-selected");

    let mut mentions = gallery("mentions");
    click(&mut mentions, "Project comment");
    mentions.get_by_label("Project comment").type_text("@Ad");
    mentions.run_steps(3);
    capture(&mut mentions, "mentions", "10-suggestions");
    click(&mut mentions, "Ada");
    assert_text(&mentions, "Comment @Ada ");
    capture(&mut mentions, "mentions", "20-selected");
}

/// Traverse two levels in each hierarchical control. Example: Design → Components.
#[test]
fn hierarchical_controls_accept_a_leaf() {
    for slug in ["cascader", "tree-select", "tree"] {
        let mut panel = gallery(slug);
        if slug == "cascader" {
            click(&mut panel, "Choose a path");
        } else if slug == "tree-select" {
            click(&mut panel, "Choose a folder");
        }
        click(&mut panel, "Design");
        assert!(panel.query_by_label("Components").is_some(), "{slug}");
        capture(&mut panel, slug, "10-expanded");
        click(&mut panel, "Components");
        assert_text(&panel, "Selected Design / Components");
        capture(&mut panel, slug, "20-selected");
    }
}

/// Select a different date or confirm a time. Example: Hour 01 and Minute 02 → 01:02.
#[test]
fn calendar_and_datetime_pickers_commit_valid_values() {
    let mut calendar = gallery("calendar");
    click(&mut calendar, "Nov");
    click(&mut calendar, "Dec");
    assert_text(&calendar, "Dec");
    click(&mut calendar, "15");
    assert_text(&calendar, "Selected 2026-12-15");
    capture(&mut calendar, "calendar", "10-selected");

    let mut date = gallery("date-picker");
    click(&mut date, "Choose date");
    capture(&mut date, "date-picker", "10-open");
    click(&mut date, "15");
    assert_text(&date, "Selected 2026-11-15");
    capture(&mut date, "date-picker", "20-selected");

    let mut time = gallery("time-picker");
    click(&mut time, "Choose time");
    click(&mut time, "Hour 01");
    click(&mut time, "Minute 02");
    capture(&mut time, "time-picker", "10-open");
    click(&mut time, "Set time");
    assert_text(&time, "Selected 01:02");
    capture(&mut time, "time-picker", "20-selected");
}

/// Verify searchable choices and controlled multiple values. Example: filtering Be exposes Beijing and Berlin.
#[test]
fn select_filters_clears_and_enforces_the_multiple_limit() {
    let mut picker = gallery("select");
    click(&mut picker, "City chooser");
    assert!(picker.get_by_label("Search City chooser").is_focused());
    picker.get_by_label("Search City chooser").type_text("Be");
    picker.run_steps(3);
    assert!(picker.query_by_label("Beijing").is_some());
    assert!(picker.query_by_label("Paris").is_none());
    capture(&mut picker, "select", "30-search-filter");
    picker.key_press(Key::ArrowDown);
    picker.key_press(Key::Enter);
    picker.run_steps(3);
    assert_text(&picker, "Selected city Berlin");
    click(&mut picker, "Clear City chooser");
    assert_text(&picker, "No city selected");

    click(&mut picker, "Team members");
    click(&mut picker, "Cole Reed");
    assert!(
        picker
            .get_by_label("Mia Blake")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut picker, "select", "40-multiple-limit");
    click(&mut picker, "Mia Blake");
    picker.key_press(Key::Escape);
    picker.run_steps(3);
    assert!(picker.query_by_label("Remove Mia Blake").is_none());
    click(&mut picker, "Remove Cole Reed");
    assert!(picker.query_by_label("Remove Cole Reed").is_none());
    click(&mut picker, "Clear Team members");
    assert!(picker.query_by_label("Remove Ada Swift").is_none());
}

/// Exercise free tags, separator tokenization, and a source returning results out of order.
#[test]
fn select_creates_tags_and_ignores_late_remote_results() {
    let mut picker = gallery("select");
    click(&mut picker, "Tags");
    // Like rc-select's tokenSeparators, every segment (the trailing one too) becomes a tag,
    // the search clears and the dropdown closes.
    picker.get_by_label("Search Tags").type_text("UI,API;Draft");
    picker.run_steps(4);
    assert!(picker.query_by_label("Remove UI").is_some());
    assert!(picker.query_by_label("Remove API").is_some());
    assert!(picker.query_by_label("Remove Draft").is_some());
    assert!(picker.query_by_label("Search Tags").is_none());
    click(&mut picker, "Tags");
    picker
        .get_by_label("Search Tags")
        .type_text("Documentation");
    picker.run_steps(3);
    picker.key_press(Key::Enter);
    picker.run_steps(3);
    assert!(picker.query_by_label("Remove Documentation").is_some());
    capture(&mut picker, "select", "50-tags");
    picker.key_press(Key::Escape);
    picker.run_steps(3);

    click(&mut picker, "Remote people");
    picker.get_by_label("Search Remote people").type_text("L");
    picker.run_steps(2);
    assert_text(&picker, "Searching");
    picker.get_by_label("Search Remote people").type_text("e");
    picker.run_steps(8);
    assert!(picker.query_by_label("Leia Organa").is_some());
    assert!(picker.query_by_label("Luke Skywalker").is_none());
    capture(&mut picker, "select", "60-remote-results");
    click(&mut picker, "Leia Organa");
    picker.run_steps(28);
    assert_text(&picker, "Earlier responses ignored 1");
    assert!(picker.query_by_label("Remove Leia Organa").is_some());
}

/// Verify a fractional step works with reversed bounds and commits rounded user edits.
#[test]
fn numeric_precision_and_bound_changes_keep_controlled_values() {
    let mut panel = gallery("input-number");
    click(&mut panel, "Increase Fractional quantity");
    assert_text(&panel, "1.25 kg");
    click(&mut panel, "Narrow bounds");
    assert_text(&panel, "Controlled value 99, maximum 10");
    assert!(
        panel
            .get_by_label("Increase Controlled quantity")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut panel, "input-number", "20-controlled-out-of-range");
    click(&mut panel, "Decrease Controlled quantity");
    assert_text(&panel, "Controlled value 10, maximum 10");
}

/// Verify bounded date and time ranges. Example: an end date that precedes the start is disabled.
#[test]
fn date_and_time_ranges_commit_only_ordered_endpoints() {
    let mut date = gallery("date-picker");
    click(&mut date, "Start date");
    assert!(date.get_by_label("8").accesskit_node().is_disabled());
    click(&mut date, "15");
    assert!(date.query_by_label("15/11/2026").is_some());
    click(&mut date, "End date");
    assert!(date.get_by_label("14").accesskit_node().is_disabled());
    click(&mut date, "20");
    assert_text(&date, "Booking 15/11/2026 to 20/11/2026");
    capture(&mut date, "date-picker", "30-range-format");

    let mut time = gallery("time-picker");
    click(&mut time, "Shift start");
    assert!(time.query_by_label("Minute 02").is_none());
    click(&mut time, "Hour 01");
    click(&mut time, "Minute 15");
    click(&mut time, "Second 10");
    click(&mut time, "Set time");
    click(&mut time, "Shift end");
    assert!(time.get_by_label("Set time").accesskit_node().is_disabled());
    click(&mut time, "Hour 02");
    click(&mut time, "Second 20");
    click(&mut time, "Set time");
    assert_text(&time, "Shift 01:15:10 to 02:00:20");
    capture(&mut time, "time-picker", "30-range-seconds");
}

/// Exercise each alternate DatePicker panel from its trigger to its committed display.
#[test]
fn alternate_date_panels_commit_corresponding_periods() {
    let mut demo = gallery("date-picker");
    for (trigger, initial, cell, output, shot) in [
        (
            "Choose month",
            "2026",
            "November",
            "2026-11",
            "50-month-panel",
        ),
        (
            "Choose quarter",
            "2026",
            "Q4",
            "2026-Q4",
            "55-quarter-panel",
        ),
        ("Choose year", "2020-2029", "2027", "2027", "60-year-panel"),
        (
            "Choose week",
            "Nov 2026",
            "Week 47",
            "2026-47",
            "65-week-panel",
        ),
    ] {
        click(&mut demo, trigger);
        assert_text(&demo, initial);
        capture(&mut demo, "date-picker", shot);
        click(&mut demo, cell);
        assert!(
            demo.query_by_label(output).is_some(),
            "missing committed {output}"
        );
    }
    capture(&mut demo, "date-picker", "70-selected-periods");
}

/// Verify locale weekday order, range bounds, disabled dates and switching Calendar modes.
#[test]
fn calendar_localizes_and_preserves_its_range_when_the_mode_changes() {
    let mut calendar = gallery("calendar");
    assert!(calendar.get_by_label("9").accesskit_node().is_disabled());
    assert!(calendar.get_by_label("13").accesskit_node().is_disabled());
    calendar.get_by_label("12").focus();
    calendar.run_steps(3);
    calendar.key_press(Key::ArrowRight);
    calendar.run_steps(3);
    assert!(calendar.get_by_label("14").is_focused());
    calendar.key_press(Key::Enter);
    calendar.run_steps(3);
    assert_text(&calendar, "Selected 2026-11-14");
    click(&mut calendar, "15");
    assert_text(&calendar, "Selected 2026-11-15");
    click(&mut calendar, "简体中文");
    assert_text(&calendar, "2026年");
    assert_text(&calendar, "11月");
    capture(&mut calendar, "calendar", "20-localized-month");
    click(&mut calendar, "11月");
    assert!(calendar.query_by_label("10月").is_none());
    assert!(calendar.query_by_label("12月").is_some());
    capture(&mut calendar, "calendar", "22-localized-month-options");
    calendar.key_press(Key::Escape);
    calendar.run_steps(3);
    click(&mut calendar, "年");
    assert_text(&calendar, "2026年");
    assert!(calendar.get_by_label("10月").accesskit_node().is_disabled());
    capture(&mut calendar, "calendar", "30-localized-year");
    click(&mut calendar, "12月");
    assert_text(&calendar, "Selected 2026-12-15");
    calendar
        .get_by_role_and_label(Role::RadioButton, "年")
        .focus();
    calendar.run_steps(3);
    calendar.key_press(Key::ArrowLeft);
    calendar.run_steps(3);
    assert!(
        calendar
            .get_by_role_and_label(Role::RadioButton, "月")
            .is_focused()
    );
    assert_text(&calendar, "12月");
    capture(&mut calendar, "calendar", "40-localized-selection");
    click(&mut calendar, "2026年");
    calendar.key_press(Key::ArrowDown);
    calendar.run_steps(3);
    calendar.key_press(Key::Enter);
    calendar.run_steps(3);
    assert_text(&calendar, "2027年");
    assert_text(&calendar, "2月");
    assert!(calendar.get_by_label("16").accesskit_node().is_disabled());
    click(&mut calendar, "15");
    assert_text(&calendar, "Selected 2027-02-15");
    capture(&mut calendar, "calendar", "45-localized-range-end");
}

/// Commit an alternate input format and retain the original date after an invalid edit.
#[test]
fn typed_date_and_time_parse_and_preserve_values_on_invalid_input() {
    let mut date = gallery("date-picker");
    type_and_commit(&mut date, "Type a date", "2026-11-17");
    assert_text(&date, "Typed date committed 2026-11-17");
    type_and_commit(&mut date, "Type a date", "2026-10-30");
    assert_text(&date, "Invalid Type a date");
    assert_text(&date, "Typed date committed 2026-11-17");
    capture(&mut date, "date-picker", "40-invalid-typed-date");
    type_and_commit(&mut date, "Type a date", "18-11-2026");
    assert_text(&date, "Typed date committed 2026-11-18");
    capture(&mut date, "date-picker", "45-typed-date");

    let mut time = gallery("time-picker");
    type_and_commit(&mut time, "Type a time", "09:30PM");
    assert_text(&time, "Typed time committed 21:30:00");
    capture(&mut time, "time-picker", "40-typed-time");
}

/// Replace a field's content and press Enter. Example: type a complete date or time.
fn type_and_commit(harness: &mut Harness<'_, Gallery>, label: &str, input: &str) {
    click(harness, label);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    harness.run_steps(2);
    harness.get_by_label(label).type_text(input);
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
}

/// Verify outside changes to the number of pages or tabs are safe.
#[test]
fn dynamic_navigation_lists_render_safely_when_they_shrink() {
    let mut pages = gallery("pagination");
    click(&mut pages, "Next page");
    click(&mut pages, "Shrink pages");
    assert_text(&pages, "Page 2 of 1");
    assert!(
        pages
            .get_by_label("Next page")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut pages, "Remove all pages");
    assert!(pages.query_by_label("Next page").is_none());

    let mut tabs = gallery("tabs");
    click(&mut tabs, "Activity");
    click(&mut tabs, "Keep summary only");
    capture(&mut tabs, "tabs", "15-one-tab");
    assert_text(&tabs, "Project summary");
    click(&mut tabs, "Remove all tabs");
    assert_text(&tabs, "No panels available");
    capture(&mut tabs, "tabs", "20-empty");
}

/// Start the normal gallery directly on one component. Example: `gallery("tabs")`.
fn gallery(slug: &str) -> Harness<'static, Gallery> {
    gallery_with_step(slug, 0.25)
}

/// Build a gallery at the requested input cadence. Example: `1.0 / 60.0` simulates 60 Hz.
fn gallery_with_step(slug: &str, step: f32) -> Harness<'static, Gallery> {
    Harness::builder()
        .with_size([740.0, 610.0])
        .with_step_dt(step)
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component(slug)
        })
}

/// Click a named target and process the interaction. Example: `click(&mut panel, "Next page")`.
fn click(harness: &mut Harness<'_, Gallery>, label: &str) {
    harness
        .query_all_by_label(label)
        .find(|node| !matches!(node.accesskit_node().role(), Role::Label | Role::TextRun))
        .unwrap_or_else(|| panic!("missing interactive widget {label:?}"))
        .click();
    harness.run_steps(3);
}

/// Verify visible status text. Example: `assert_text(&panel, "Page 2 of 9")`.
fn assert_text(harness: &Harness<'_, Gallery>, expected: &str) {
    assert!(
        harness.query_all_by_value(expected).next().is_some()
            || harness.query_all_by_label(expected).next().is_some(),
        "missing visible text {expected:?}"
    );
}

/// Save an interaction frame in the component directory. Example: `select/10-open.png`.
fn capture(harness: &mut Harness<'_, Gallery>, slug: &str, name: &str) {
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join(slug);
        fs::create_dir_all(&directory).expect("create component capture directory");
        harness
            .render()
            .expect("render component")
            .save(directory.join(format!("{name}.png")))
            .expect("save component capture");
    }
}
