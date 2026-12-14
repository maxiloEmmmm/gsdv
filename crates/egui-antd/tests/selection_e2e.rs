#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{env, fs, path::PathBuf};

use egui::{Event, ImeEvent, Key, Role, pos2};
use egui_antd::{
    Branch, BranchLoadState, BranchLoading, CascaderOptions, CascaderValue, CompletionOption,
    CompletionOptions, ComponentDefaults, ComponentTokens, ConfigProvider, IconStyle, InputStatus,
    InputVariant, MentionsAutoSize, MentionsOptions, OfficialIcon, OptionItem, SelectGroup,
    SelectMode, SelectOptions, SelectPresentation, Size, Theme, ThemeMetrics, TreeCheckConfig,
    TreeDropPlacement, TreeNodeCheckState, TreeOptions, TreeSelectCheckOptions, TreeSelectOptions,
    TreeSelectValue, auto_complete_with, cascader_with, mentions_with, select_with, tree_checkable,
    tree_select_checkable, tree_select_with, tree_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use ui::Gallery;

/// Keep the Mentions editor focused while a popup wrapper action runs, then select by key and pointer.
#[test]
fn mentions_custom_popup_keeps_its_menu_interactive() {
    let members = ["afc163", "zombieJ", "yesmeck"].map(|member| CompletionOption {
        label: member,
        value: member,
        enabled: true,
    });
    let mut app = Harness::builder()
        .with_size([390.0, 250.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (value, actions): &mut (String, usize)| {
                paint_fixture_background(ui);
                let requested = std::cell::Cell::new(false);
                mentions_with(
                    ui,
                    "Team mention",
                    value,
                    &members,
                    MentionsOptions {
                        popup_render: Some(&|ui, menu| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    egui_antd::typography(
                                        ui,
                                        egui_antd::TextKind::Strong,
                                        "Custom Header",
                                    );
                                });
                            requested.set(
                                ui.add(
                                    egui_antd::Button::new("Log action")
                                        .size(Size::Small)
                                        .variant(egui_antd::ButtonVariant::Text),
                                )
                                .clicked(),
                            );
                            egui_antd::divider(ui, None);
                            menu(ui);
                        }),
                        ..Default::default()
                    },
                );
                *actions += usize::from(requested.get());
            },
            (String::new(), 0),
        );
    app.get_by_role_and_label(Role::MultilineTextInput, "Team mention")
        .focus();
    app.run_steps(3);
    app.event(Event::Text("@".into()));
    app.run_steps(5);
    let header = app.get_by_label("Custom Header").rect();
    assert!(header.bottom() < app.get_by_label("afc163").rect().top());
    capture(&mut app, "mentions", "native-popup-render-open");
    app.get_by_label("Log action").click();
    app.run_steps(3);
    assert_eq!(app.state().1, 1);
    assert!(
        app.get_by_role_and_label(Role::MultilineTextInput, "Team mention")
            .is_focused()
    );
    app.key_press(Key::ArrowDown);
    app.run_steps(2);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert!(app.state().0.starts_with('@') && app.state().0.len() > 2);
    assert!(app.query_by_label("Custom Header").is_none());
    app.event(Event::Text(" @y".into()));
    app.run_steps(4);
    assert!(app.query_by_label("afc163").is_none());
    app.get_by_label("yesmeck").click();
    app.run_steps(4);
    assert!(app.state().0.contains("@yesmeck "));
    assert!(app.query_by_label("Custom Header").is_none());
    capture(&mut app, "mentions", "native-popup-render-selected");
}

/// Drive a Select without the mouse. Example: Down, Down, Enter selects Europe.
#[test]
fn selects_and_wraps_with_keyboard() {
    let mut app = gallery("select");
    app.get_by_role_and_label(Role::ComboBox, "Region").focus();
    app.run_steps(3);
    press(&mut app, Key::ArrowDown);
    assert!(
        app.get_by_label("Asia Pacific")
            .accesskit_node()
            .is_selected()
            != Some(true)
    );
    press(&mut app, Key::ArrowDown);
    capture(&mut app, "select", "72-keyboard-updated");
    press(&mut app, Key::Enter);
    app.get_by_value("Selected Europe");
    assert!(
        app.get_by_role_and_label(Role::ComboBox, "Region")
            .is_focused()
    );
    press(&mut app, Key::ArrowUp);
    assert!(
        app.get_by_label("North America")
            .accesskit_node()
            .is_disabled()
    );
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Enter);
    app.get_by_value("Selected Asia Pacific");
}

/// Paint selected values in the outline and remove the last with Backspace.
/// Example: Ada and Cole → Ada when the filter is empty.
#[test]
fn keeps_multiple_chips_inside_field() {
    let mut app = gallery("select");
    click(&mut app, "Team members");
    click(&mut app, "Cole Reed");
    let field = app
        .get_by_role_and_label(Role::ComboBox, "Team members")
        .rect();
    let ada = app.get_by_label("Remove Ada Swift").rect();
    let cole = app.get_by_label("Remove Cole Reed").rect();
    assert!(field.contains_rect(ada) && field.contains_rect(cole));
    assert_eq!(ada.height(), 24.0);
    let search = app.get_by_label("Search Team members");
    assert!(field.contains_rect(search.rect()) && search.is_focused());
    assert!(search.rect().left() >= cole.right());
    let shot = capture(&mut app, "select", "73-inline-multiple");
    let sample = pos2(ada.right() - 15.0, ada.bottom() - 3.0);
    assert_eq!(
        shot.get_pixel(sample.x as u32, sample.y as u32).0,
        [240, 240, 240, 255]
    );
    press(&mut app, Key::Backspace);
    assert!(app.query_by_label("Remove Cole Reed").is_none());
    assert!(app.query_by_label("Remove Ada Swift").is_some());
}

/// Fit a prefix of selected tags around the summary and inline search. Example: a narrower field shows `+ 5 ...`.
#[test]
fn select_responsive_tags_fit_the_field_and_inline_search() {
    let labels = (10..10_010)
        .map(|index| {
            let letter = char::from_digit(((index - 10) % 26 + 10) as u32, 36).unwrap();
            format!("Long Label: {letter}{index}")
        })
        .collect::<Vec<_>>();
    let choices = labels
        .iter()
        .map(|label| OptionItem {
            label,
            enabled: true,
        })
        .collect::<Vec<_>>();
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (width, selected)| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("responsive-tags"),
                    "Items",
                    &choices,
                    SelectMode::Multiple(selected),
                    SelectOptions {
                        presentation: SelectPresentation {
                            field_width: Some(*width),
                            responsive_tags: true,
                            ..Default::default()
                        },
                        show_search: true,
                        placeholder: "Select Item...",
                        ..Default::default()
                    },
                );
            },
            (440.0, vec![0, 2, 7, 9, 10]),
        );
    let field = "Items";
    let first = format!("Remove {}", labels[0]);
    let second = format!("Remove {}", labels[2]);
    app.get_by_label(&first);
    app.get_by_label(&second);
    app.get_by_label("+ 3 ...");
    assert_eq!(
        app.get_by_role_and_label(Role::ComboBox, field)
            .rect()
            .height(),
        32.0
    );
    capture(&mut app, "select", "97-responsive-wide");

    app.state_mut().0 = 244.0;
    app.run_steps(3);
    assert!(app.query_by_label(&second).is_none());
    app.get_by_label("+ 4 ...");
    assert_eq!(
        app.get_by_role_and_label(Role::ComboBox, field)
            .rect()
            .height(),
        32.0
    );
    capture(&mut app, "select", "98-responsive-narrow");
    app.state_mut().0 = 110.0;
    app.run_steps(3);
    assert!(app.query_by_label(&first).is_none());
    app.get_by_label("+ 5 ...");

    app.state_mut().0 = 244.0;
    app.run_steps(3);
    let trigger = app.get_by_role_and_label(Role::ComboBox, field);
    trigger.focus();
    app.run_steps(3);
    app.key_press(Key::ArrowDown);
    app.run_steps(3);
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, &labels[9999])
            .is_none()
    );
    let editor = "Search Items";
    app.get_by_label(editor).type_text(&labels[1]);
    app.run_steps(3);
    app.get_by_role_and_label(Role::ListBoxOption, &labels[1]);
    assert!(app.query_by_label(&first).is_none());
    assert_eq!(
        app.get_by_role_and_label(Role::ComboBox, field)
            .rect()
            .height(),
        32.0
    );
    capture(&mut app, "select", "102-responsive-search");

    app.key_press(Key::Enter);
    app.run_steps(3);
    assert!(app.state().1.contains(&1));
    app.get_by_label(&first).click();
    app.run_steps(3);
    assert!(!app.state().1.contains(&0));
    app.get_by_label(&second);
    assert_eq!(app.state().1.len(), 5);
}

/// Query a single Select with IME preedit and keep its focus through commit.
#[test]
fn inline_search_keeps_ime_focus() {
    let mut app = gallery("select");
    click(&mut app, "City chooser");
    let field = app
        .get_by_role_and_label(Role::ComboBox, "City chooser")
        .rect();
    let search = app.get_by_label("Search City chooser");
    assert!(search.is_focused() && field.contains_rect(search.rect()));
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "B".into(),
        active_range_chars: None,
    }));
    app.run_steps(3);
    assert!(app.get_by_label("Search City chooser").is_focused());
    app.event(Event::Ime(ImeEvent::Commit("Be".into())));
    app.run_steps(3);
    assert!(app.query_by_label("Berlin").is_some());
    assert!(app.query_by_label("Paris").is_none());
    capture(&mut app, "select", "76-inline-search");
    press(&mut app, Key::Escape);
    assert!(app.query_by_label("Berlin").is_none());
    assert!(
        app.get_by_role_and_label(Role::ComboBox, "City chooser")
            .is_focused()
    );
}

/// Move across Cascader columns. Example: Design → Documents → Components.
#[test]
fn traverses_cascader_without_leaving_trigger_focus() {
    let mut app = gallery("cascader");
    let trigger = app.get_by_role_and_label(Role::ComboBox, "Choose a path");
    trigger.focus();
    app.run_steps(3);
    press(&mut app, Key::ArrowDown);
    assert!(app.get_by_label("Design").accesskit_node().is_selected() == Some(true));
    press(&mut app, Key::ArrowRight);
    assert!(
        app.get_by_label("Components")
            .accesskit_node()
            .is_selected()
            == Some(true)
    );
    press(&mut app, Key::ArrowLeft);
    assert!(app.get_by_label("Design").accesskit_node().is_selected() == Some(true));
    press(&mut app, Key::ArrowRight);
    capture(&mut app, "cascader", "30-keyboard-branch");
    press(&mut app, Key::Enter);
    app.get_by_value("Selected Design / Components");
    assert!(
        app.get_by_role_and_label(Role::ComboBox, "Choose a path")
            .is_focused()
    );
}

/// Open TreeSelect through the left switcher and reveal the selected path again on reopen.
#[test]
fn tree_select_reveals_its_selected_path() {
    let mut app = gallery("tree-select");
    click(&mut app, "Choose a folder");
    let arrow = app.get_by_label("Expand Design").rect();
    let title = app.get_by_label("Design").rect();
    assert_eq!(arrow.width(), 24.0);
    assert!(arrow.right() <= title.left());
    click(&mut app, "Expand Design");
    let child = app.get_by_label("Components").rect();
    assert_eq!(child.left() - title.left(), 24.0);
    capture(&mut app, "tree-select", "30-offset-and-selection");
    click(&mut app, "Components");
    click(&mut app, "Choose a folder");
    assert_eq!(
        app.get_by_label("Components")
            .accesskit_node()
            .is_selected(),
        Some(true)
    );
    capture(&mut app, "tree-select", "40-reopened-selection");
}

/// Link parent and child checks, then remove the selected subtree through its tag.
#[test]
fn tree_select_links_parent_checks_and_search() {
    use egui::accesskit::Toggled;

    let mut app = gallery("tree-select");
    click(&mut app, "Checkable folders");
    let check = |app: &Harness<'_, Gallery>, name: &str| {
        app.get_by_role_and_label(Role::CheckBox, name)
            .accesskit_node()
            .toggled()
    };
    click(&mut app, "Expand Design");
    assert_eq!(check(&app, "Check Components"), Some(Toggled::False));
    click(&mut app, "Check Components");
    assert_eq!(check(&app, "Check Design"), Some(Toggled::Mixed));
    assert!(app.query_by_label("Remove Components").is_some());
    let mixed = app.get_by_label("Check Design").rect().center();
    let frame = capture(&mut app, "tree-select", "50-checkable-half-selected");
    assert_eq!(
        frame.get_pixel(mixed.x as u32, mixed.y as u32).0,
        [22, 119, 255, 255]
    );

    click(&mut app, "Check Design");
    assert_eq!(check(&app, "Check Components"), Some(Toggled::True));
    assert_eq!(check(&app, "Check Tokens"), Some(Toggled::True));
    assert!(app.query_by_label("Remove Design").is_some());
    assert!(app.query_by_label("Remove Components").is_none());
    capture(&mut app, "tree-select", "60-checkable-parent-selected");

    click(&mut app, "Remove Design");
    assert_eq!(check(&app, "Check Tokens"), Some(Toggled::False));
    let search = app.get_by_label("Search Checkable folders");
    search.focus();
    app.run_steps(3);
    app.get_by_label("Search Checkable folders")
        .type_text("Tokens");
    app.run_steps(3);
    assert_eq!(check(&app, "Check Design"), Some(Toggled::False));
    assert!(app.query_by_label("Check Components").is_none());
    assert!(app.query_by_label("Check Tokens").is_some());
    capture(&mut app, "tree-select", "70-checkable-filtered");
    press(&mut app, Key::ArrowDown);
    press(&mut app, Key::Enter);
    assert!(app.query_by_label("Remove Tokens").is_some());
    assert_eq!(check(&app, "Check Design"), Some(Toggled::Mixed));
    click(&mut app, "Clear Checkable folders");
    assert!(app.query_by_label("Remove Tokens").is_none());
}

/// Verify independent checks and disabled nodes with a real popup and painted focus states.
#[test]
fn tree_select_respects_disabled_and_strict_checks() {
    use egui::accesskit::Toggled;

    let check = |app: &Harness<'_, Gallery>, label: &str| {
        let node = app.get_by_role_and_label(Role::CheckBox, label);
        (
            node.accesskit_node().toggled(),
            node.accesskit_node().is_disabled(),
        )
    };
    let mut app = gallery("tree-select");
    click(&mut app, "Linked folder checks");
    assert_eq!(check(&app, "Check Tokens"), (Some(Toggled::True), true));
    click(&mut app, "Check Design");
    assert_eq!(
        check(&app, "Check Components"),
        (Some(Toggled::True), false)
    );
    capture(&mut app, "tree-select", "80-linked-disabled-child");
    click(&mut app, "Check Design");
    assert_eq!(
        check(&app, "Check Components"),
        (Some(Toggled::False), false)
    );
    assert_eq!(check(&app, "Check Tokens"), (Some(Toggled::True), true));
    click(&mut app, "Expand Engineering");
    assert_eq!(check(&app, "Check Examples"), (Some(Toggled::False), true));
    click(&mut app, "Check Examples");
    assert_eq!(
        check(&app, "Check Engineering"),
        (Some(Toggled::False), false)
    );

    press(&mut app, Key::Escape);
    click(&mut app, "Independent folder checks");
    click(&mut app, "Check Design");
    assert_eq!(
        check(&app, "Check Components"),
        (Some(Toggled::False), false)
    );
    click(&mut app, "Check Components");
    assert_eq!(check(&app, "Check Design"), (Some(Toggled::True), false));
    assert_eq!(check(&app, "Check Tokens"), (Some(Toggled::True), true));
    capture(&mut app, "tree-select", "90-strict-parent-and-child");
    click(&mut app, "Remove Design");
    assert_eq!(check(&app, "Check Design"), (Some(Toggled::False), false));
    assert_eq!(
        check(&app, "Check Components"),
        (Some(Toggled::True), false)
    );
    capture(&mut app, "tree-select", "92-strict-child-retained");
}

/// Complete from the middle of a mention. Example: `Review@A|da today` → `Review @Ada today`.
#[test]
fn mentions_preserve_text_after_the_caret() {
    let mut app = gallery("mentions");
    click(&mut app, "Project comment");
    app.get_by_label("Project comment")
        .type_text("Review@Ada today");
    app.run_steps(3);
    for _ in 0..8 {
        press(&mut app, Key::ArrowLeft);
    }
    let field = app.get_by_label("Project comment").rect();
    let option = app.get_by_label("Ada").rect();
    assert!(option.left() > field.left() + 30.0);
    assert!(option.width() < field.width());
    capture(&mut app, "mentions", "30-caret-suggestions");
    click(&mut app, "Ada");
    app.get_by_value("Comment Review @Ada today");
    assert!(app.get_by_label("Project comment").is_focused());
    capture(&mut app, "mentions", "40-caret-replacement");
}

/// Select limits visible chips, uses custom matching, and preserves the active query after selection.
#[test]
fn select_configures_tags_and_search() {
    let search = std::cell::RefCell::new(Vec::new());
    let choices = [
        OptionItem {
            label: "Alpha",
            enabled: true,
        },
        OptionItem {
            label: "Beta",
            enabled: true,
        },
        OptionItem {
            label: "Gamma",
            enabled: true,
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, picked| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("configured-select"),
                    "Groups",
                    &choices,
                    SelectMode::Multiple(picked),
                    SelectOptions {
                        presentation: SelectPresentation {
                            size: Some(Size::Large),
                            variant: Some(InputVariant::Underlined),
                            status: InputStatus::Warning,
                            max_tag_count: Some(1),
                            max_tag_text_length: Some(3),
                            list_height: 80.0,
                            popup_width: Some(210.0),
                            not_found: "Nothing to select",
                            auto_clear_search: false,
                            filter: Some(&|search, option| option.label.starts_with(search)),
                            on_search: Some(&|value| search.borrow_mut().push(value.to_owned())),
                            ..Default::default()
                        },
                        show_search: true,
                        ..Default::default()
                    },
                );
            },
            vec![0, 1],
        );
    app.get_by_label("Remove Alpha");
    app.get_by_label("+ 1 ...");
    assert!(app.query_by_label("Remove Beta").is_none());
    app.get_by_role_and_label(Role::ComboBox, "Groups").click();
    app.run_steps(3);
    app.get_by_label("Search Groups").type_text("am");
    app.run_steps(3);
    app.get_by_value("Nothing to select");
    app.key_press(Key::Backspace);
    app.key_press(Key::Backspace);
    app.run_steps(3);
    app.get_by_label("Search Groups").type_text("Ga");
    app.run_steps(3);
    app.get_by_label("Gamma").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 1, 2]);
    assert_eq!(
        app.get_by_label("Search Groups")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("Ga")
    );
    assert_eq!(search.borrow().first().map(String::as_str), Some("am"));
    assert_eq!(search.borrow().last().map(String::as_str), Some("Ga"));
    capture(&mut app, "select", "78-configured-tag-limit");
}

/// Hide selected rows while keeping original indices and restoring removed tags to the list.
#[test]
fn select_hides_selected_and_restores_removed_options() {
    let options = ["Apples", "Nails", "Bananas", "Helicopters"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    let mut app = Harness::builder()
        .with_size([480.0, 280.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, selected| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("hide-selected"),
                    "Available items",
                    &options,
                    SelectMode::Multiple(selected),
                    SelectOptions {
                        presentation: SelectPresentation {
                            field_width: Some(320.0),
                            hide_selected: true,
                            ..Default::default()
                        },
                        placeholder: "Inserted are removed",
                        show_search: true,
                        ..Default::default()
                    },
                );
            },
            Vec::<usize>::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Available items")
        .click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::ListBoxOption, "Apples")
        .click();
    app.run_steps(3);
    assert_eq!(*app.state(), [0]);
    app.get_by_label("Remove Apples");
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "Apples")
            .is_none()
    );
    capture(&mut app, "select", "110-hide-selected");
    app.get_by_label("Search Available items").type_text("ban");
    app.run_steps(3);
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "Nails")
            .is_none()
    );
    app.get_by_role_and_label(Role::ListBoxOption, "Bananas");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(*app.state(), [0, 2]);
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "Bananas")
            .is_none()
    );
    app.get_by_label("Remove Apples").click();
    app.run_steps(3);
    assert_eq!(*app.state(), [2]);
    app.get_by_role_and_label(Role::ListBoxOption, "Apples");
    let helicopters = app
        .get_by_role_and_label(Role::ListBoxOption, "Helicopters")
        .rect();
    let nails = app
        .get_by_role_and_label(Role::ListBoxOption, "Nails")
        .rect();
    assert_eq!(helicopters.top() - nails.top(), 32.0);
    capture(&mut app, "select", "112-hide-selected-restored");
    for label in ["Apples", "Nails", "Helicopters"] {
        app.get_by_role_and_label(Role::ListBoxOption, label)
            .click();
        app.run_steps(3);
    }
    assert_eq!(*app.state(), [2, 0, 1, 3]);
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
    app.get_by_label("No data");
    capture(&mut app, "select", "114-hide-selected-empty");
}

/// Grouped Select keeps source indices while skipping headings and disabled rows.
#[test]
fn select_groups_virtualize_and_preserve_selection_indices() {
    use std::cell::Cell;

    let labels = (0..10_000)
        .map(|index| format!("Member {index:05}"))
        .collect::<Vec<_>>();
    let options = labels
        .iter()
        .enumerate()
        .map(|(index, label)| OptionItem {
            label,
            enabled: index != 1,
        })
        .collect::<Vec<_>>();
    let groups = [
        SelectGroup {
            label: "First team",
            start: 0,
            end: 1,
        },
        SelectGroup {
            label: "Second team",
            start: 1,
            end: 5_000,
        },
        SelectGroup {
            label: "Third team",
            start: 5_000,
            end: options.len(),
        },
    ];
    let paints = Cell::new(0);
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("grouped-select"),
                    "Members",
                    &options,
                    SelectMode::Single(value),
                    SelectOptions {
                        presentation: SelectPresentation {
                            groups: &groups,
                            popup_width: Some(200.0),
                            option_render: Some(&|painter, rect, data| {
                                paints.set(paints.get() + 1);
                                painter.text(
                                    rect.left_center(),
                                    egui::Align2::LEFT_CENTER,
                                    data.option.label,
                                    ThemeMetrics::NORMAL.font(Size::Middle),
                                    if data.option.enabled {
                                        Theme::LIGHT.text
                                    } else {
                                        Theme::LIGHT.muted
                                    },
                                );
                            }),
                            ..Default::default()
                        },
                        show_search: true,
                        ..Default::default()
                    },
                );
            },
            None,
        );
    app.get_by_role_and_label(Role::ComboBox, "Members").click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::Heading, "First team");
    app.get_by_role_and_label(Role::Heading, "Second team");
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "Second team")
            .is_none()
    );
    assert!(app.query_by_label("Member 09999").is_none());
    assert!((1..55).contains(&paints.get()));
    capture(&mut app, "select", "86-grouped-options");
    app.key_press(Key::ArrowDown);
    app.run_steps(3);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(*app.state(), Some(2));

    app.get_by_role_and_label(Role::ComboBox, "Members").click();
    app.run_steps(3);
    app.get_by_label("Search Members").type_text("Third team");
    app.run_steps(3);
    app.get_by_role_and_label(Role::Heading, "Third team");
    app.get_by_label("Member 05000");
    assert!(app.query_by_label("First team").is_none());
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(*app.state(), Some(5_000));

    app.get_by_role_and_label(Role::ComboBox, "Members").click();
    app.run_steps(3);
    app.get_by_label("Search Members").type_text("09999");
    app.run_steps(3);
    app.get_by_role_and_label(Role::Heading, "Third team");
    app.get_by_label("Member 09999");
    assert!(app.query_by_label("Member 09998").is_none());
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(*app.state(), Some(9_999));
}

/// Sort groups and options with the current query while preserving the selected source index.
#[test]
fn select_sorts_grouped_matches_and_keeps_query() {
    let choices = [
        OptionItem {
            label: "Liam",
            enabled: true,
        },
        OptionItem {
            label: "Lee",
            enabled: true,
        },
        OptionItem {
            label: "Lilly",
            enabled: true,
        },
        OptionItem {
            label: "Luke",
            enabled: true,
        },
    ];
    let groups = [
        SelectGroup {
            label: "B team",
            start: 0,
            end: 2,
        },
        SelectGroup {
            label: "A team",
            start: 2,
            end: 4,
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, values| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("select-sorted"),
                    "Sorted names",
                    &choices,
                    SelectMode::Multiple(values),
                    SelectOptions {
                        presentation: SelectPresentation {
                            groups: &groups,
                            auto_clear_search: false,
                            filter_sort: Some(&|a, b, query| {
                                if query.is_empty() {
                                    a.label().cmp(b.label())
                                } else {
                                    b.label().cmp(a.label())
                                }
                            }),
                            ..Default::default()
                        },
                        show_search: true,
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Sorted names")
        .click();
    app.run_steps(3);
    assert!(app.get_by_label("A team").rect().top() < app.get_by_label("B team").rect().top());
    app.get_by_label("Search Sorted names").type_text("L");
    app.run_steps(3);
    assert!(app.get_by_label("B team").rect().top() < app.get_by_label("A team").rect().top());
    assert!(app.get_by_label("Liam").rect().top() < app.get_by_label("Lee").rect().top());
    assert!(app.get_by_label("Luke").rect().top() < app.get_by_label("Lilly").rect().top());
    capture(&mut app, "select", "87-sorted-groups");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &[0]);
    assert_eq!(
        app.get_by_label("Search Sorted names")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("L")
    );
}

/// The proposed tag and existing results share one keyboard order.
#[test]
fn select_navigates_between_proposed_tag_and_existing_option() {
    let choices = [
        OptionItem {
            label: "Alpha",
            enabled: true,
        },
        OptionItem {
            label: "Archived",
            enabled: false,
        },
    ];
    let mut app = Harness::builder().build_ui_state(
        |ui, values| {
            select_with(
                ui,
                egui::Id::unique("select-tag-candidate"),
                "Tag choices",
                &choices,
                SelectMode::Tags(values),
                SelectOptions::default(),
            );
        },
        Vec::new(),
    );
    app.get_by_role_and_label(Role::ComboBox, "Tag choices")
        .click();
    app.run_steps(3);
    app.get_by_label("Search Tag choices").type_text("A");
    app.run_steps(3);
    assert!(
        app.get_by_role_and_label(Role::ListBoxOption, "A")
            .rect()
            .top()
            < app
                .get_by_role_and_label(Role::ListBoxOption, "Alpha")
                .rect()
                .top()
    );
    app.key_press(Key::ArrowDown);
    app.run_steps(2);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &["Alpha"]);

    app.get_by_label("Search Tag choices").type_text("A");
    app.run_steps(3);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &["Alpha", "A"]);
}

/// A local multi-select accepts pasted option labels up to its count limit.
#[test]
fn select_tokenizes_paste_in_multiple_mode() {
    let choices = [
        OptionItem {
            label: "One",
            enabled: true,
        },
        OptionItem {
            label: "Locked",
            enabled: false,
        },
        OptionItem {
            label: "Two",
            enabled: true,
        },
        OptionItem {
            label: "Three",
            enabled: true,
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, values| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("select-token-paste"),
                    "Pasted names",
                    &choices,
                    SelectMode::Multiple(values),
                    SelectOptions {
                        presentation: SelectPresentation {
                            token_separators: &["\r\n", "\n", "::"],
                            ..Default::default()
                        },
                        show_search: true,
                        max_count: Some(2),
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Pasted names")
        .click();
    app.run_steps(3);
    app.event(Event::Paste(
        "Two::Locked\r\nOne::One::missing::Three".to_owned(),
    ));
    app.run_steps(3);
    assert_eq!(app.state(), &[2, 0]);
    app.get_by_label("Remove One");
    app.get_by_label("Remove Two");
    assert!(app.query_by_label("Search Pasted names").is_none());
    capture(&mut app, "select", "88-pasted-multiple-tokens");
}

/// A custom tag parser waits for committed text, deduplicates and omits disabled values.
#[test]
fn select_tokenizes_committed_tags_and_ignores_preedit() {
    let choices = [OptionItem {
        label: "Locked",
        enabled: false,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, values| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("select-custom-tokenizer"),
                    "Pasted tags",
                    &choices,
                    SelectMode::Tags(values),
                    SelectOptions {
                        presentation: SelectPresentation {
                            tokenize: Some(&|text| {
                                text.contains('/')
                                    .then(|| text.split('/').map(str::to_owned).collect())
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            vec!["Existing".to_owned()],
        );
    app.get_by_role_and_label(Role::ComboBox, "Pasted tags")
        .click();
    app.run_steps(3);
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "Alpha/Alpha/Locked/Beta".to_owned(),
        active_range_chars: None,
    }));
    app.run_steps(3);
    assert_eq!(app.state(), &["Existing"]);
    app.get_by_label("Search Pasted tags");
    app.event(Event::Ime(ImeEvent::Commit(
        "Alpha/Alpha/Locked/Beta".to_owned(),
    )));
    app.run_steps(3);
    assert_eq!(app.state(), &["Existing", "Alpha", "Beta"]);
    assert!(app.query_by_label("Search Pasted tags").is_none());
    capture(&mut app, "select", "89-custom-tokenizer");
}

/// Check both documented tags tokenizers. Example: `"San Francisco, CA", New York` yields two tags.
#[test]
fn select_supports_official_tags_paste_examples() {
    for (custom, input, expected, photo) in [
        (
            false,
            "One,Two,",
            ["One", "Two"],
            "116-automatic-tokenization",
        ),
        (
            true,
            "\"San Francisco, CA\", New York",
            ["San Francisco, CA", "New York"],
            "118-custom-tokenization",
        ),
    ] {
        let tokenize = |input: &str| {
            let mut parts = input.split('"');
            let mut tokens = Vec::new();
            while let Some(unquoted) = parts.next() {
                tokens.extend(unquoted.split([',', '\n']).map(str::to_owned));
                tokens.extend(parts.next().map(str::to_owned));
            }
            Some(tokens)
        };
        let mut app = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, values| {
                    paint_fixture_background(ui);
                    select_with(
                        ui,
                        egui::Id::unique("official-tags-tokenizer"),
                        "Tags",
                        &[],
                        SelectMode::Tags(values),
                        SelectOptions {
                            presentation: SelectPresentation {
                                field_width: Some(320.0),
                                token_separators: if custom { &[] } else { &[","] },
                                tokenize: if custom { Some(&tokenize) } else { None },
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                },
                Vec::new(),
            );
        app.get_by_role_and_label(Role::ComboBox, "Tags").click();
        app.run_steps(3);
        app.event(Event::Paste(input.to_owned()));
        app.run_steps(3);
        assert_eq!(app.state(), &expected);
        for label in expected {
            app.get_by_label(&format!("Remove {label}"));
        }
        capture(&mut app, "select", photo);
    }
}

/// Exercise custom Select chrome with a 10k-option list and caller-controlled popup transitions.
#[test]
fn select_renders_only_visible_custom_rows_and_reports_open_changes() {
    use std::cell::{Cell, RefCell};

    let labels = (0..10_000)
        .map(|index| format!("Item {index:05}"))
        .collect::<Vec<_>>();
    let choices = labels
        .iter()
        .map(|label| OptionItem {
            label,
            enabled: true,
        })
        .collect::<Vec<_>>();
    let calls = Cell::new(0);
    let requested = RefCell::new(Vec::new());
    let label_rect = Cell::new(egui::Rect::NOTHING);
    let option_rect = Cell::new(egui::Rect::NOTHING);
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (open, selected)| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("controlled-render"),
                    "Custom Select",
                    &choices,
                    SelectMode::Single(selected),
                    SelectOptions {
                        presentation: SelectPresentation {
                            open: Some(*open),
                            on_open_change: Some(&|open| requested.borrow_mut().push(open)),
                            popup_render: Some(&|ui, list| {
                                list(ui);
                                egui_antd::typography(
                                    ui,
                                    egui_antd::TextKind::Body,
                                    "Visible options",
                                );
                            }),
                            option_render: Some(&|painter, rect, option| {
                                calls.set(calls.get() + 1);
                                if option.index == 1 {
                                    option_rect.set(rect);
                                }
                                painter.rect_filled(
                                    rect.shrink(2.0),
                                    4,
                                    egui::Color32::from_rgb(82, 196, 26),
                                );
                            }),
                            label_render: Some(&|painter, rect, value| {
                                assert_eq!(value.option.label, "Item 00001");
                                label_rect.set(rect);
                                painter.rect_filled(
                                    rect.shrink(2.0),
                                    4,
                                    egui::Color32::from_rgb(22, 119, 255),
                                );
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            (false, None),
        );
    assert_eq!(calls.get(), 0);
    app.get_by_role_and_label(Role::ComboBox, "Custom Select")
        .click();
    app.run_steps(3);
    assert_eq!(*requested.borrow(), [true]);
    assert!(app.query_by_label("Item 00001").is_none());

    app.state_mut().0 = true;
    app.run_steps(3);
    assert!((1..70).contains(&calls.get()));
    app.get_by_label("Visible options");
    assert!(app.query_by_label("Item 09999").is_none());
    let shot = capture(&mut app, "select", "83-custom-option-render");
    let point = option_rect.get().center();
    assert_eq!(
        shot.get_pixel(point.x as u32, point.y as u32).0,
        [82, 196, 26, 255]
    );
    app.get_by_label("Item 00001").click();
    app.run_steps(3);
    assert_eq!(app.state().1, Some(1));
    assert_eq!(*requested.borrow(), [true, false]);
    app.get_by_label("Item 00001");
    app.key_press(Key::Escape);
    app.run_steps(3);
    assert_eq!(*requested.borrow(), [true, false, false]);
    app.get_by_label("Item 00001");

    app.state_mut().0 = false;
    app.run_steps(3);
    let shot = capture(&mut app, "select", "84-custom-label-render");
    let point = label_rect.get().center();
    assert_eq!(
        shot.get_pixel(point.x as u32, point.y as u32).0,
        [22, 119, 255, 255]
    );
    assert!(app.query_by_label("Item 00001").is_none());
    assert_eq!(*requested.borrow(), [true, false, false]);
}

/// Add options in Select's popup. Example: typing `sam` and adding it makes it selectable.
#[test]
fn select_popup_adds_an_option_keeps_focus_and_dismisses() {
    let mut app = Harness::builder()
        .with_size([740.0, 850.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_eframe(|_| Gallery::for_component("select"));
    let picker = "Custom dropdown";
    let input = "Please enter item";
    let trigger = app.get_by_role_and_label(Role::ComboBox, picker);
    assert_eq!(trigger.rect().width(), 300.0);
    trigger.scroll_to_me();
    app.run_steps(3);
    app.get_by_role_and_label(Role::ComboBox, picker).click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::ListBoxOption, "jack");
    let editor = app.get_by_role_and_label(Role::TextInput, input);
    let choices_bottom = app.get_by_label("lucy").rect().bottom();
    assert!(editor.rect().top() > choices_bottom);
    editor.click();
    app.run_steps(3);
    let editor = app.get_by_role_and_label(Role::TextInput, input);
    assert!(editor.is_focused());
    editor.type_text("sam");
    app.run_steps(3);
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "sam")
            .is_none()
    );
    capture(&mut app, "select", "91-custom-dropdown-input");
    click(&mut app, "Add item");
    assert!(
        app.get_by_role_and_label(Role::TextInput, input)
            .is_focused()
    );
    capture(&mut app, "select", "92-custom-dropdown-added");
    app.get_by_role_and_label(Role::ListBoxOption, "sam")
        .click();
    app.run_steps(3);
    assert!(
        app.query_by_role_and_label(Role::TextInput, input)
            .is_none()
    );
    assert_eq!(
        app.get_by_role_and_label(Role::ComboBox, picker)
            .accesskit_node()
            .value()
            .as_deref(),
        Some("sam"),
    );

    app.get_by_role_and_label(Role::ComboBox, picker).click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::TextInput, input).click();
    app.run_steps(3);
    press(&mut app, Key::Escape);
    assert!(
        app.query_by_role_and_label(Role::TextInput, input)
            .is_none()
    );
    assert!(
        app.get_by_role_and_label(Role::ComboBox, picker)
            .is_focused()
    );

    app.get_by_role_and_label(Role::ComboBox, picker).click();
    app.run_steps(3);
    let outside = app.get_by_role_and_label(Role::ComboBox, "Region");
    assert!(!outside.rect().intersects(app.get_by_label("jack").rect()));
    outside.click();
    app.run_steps(3);
    assert!(
        app.query_by_role_and_label(Role::TextInput, input)
            .is_none()
    );
}

/// Use a ColorPicker and its format menu from inside a Select popup.
#[test]
fn select_popup_keeps_nested_color_format_interactive() {
    use std::cell::RefCell;

    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (selected, color)| {
                paint_fixture_background(ui);
                let color = RefCell::new(color);
                select_with(
                    ui,
                    egui::Id::unique("select-with-color"),
                    "Style",
                    &[OptionItem {
                        label: "Default style",
                        enabled: true,
                    }],
                    SelectMode::Single(selected),
                    SelectOptions {
                        presentation: SelectPresentation {
                            field_width: Some(320.0),
                            popup_render: Some(&|ui, list| {
                                list(ui);
                                egui_antd::color_picker(
                                    ui,
                                    "Custom color",
                                    &mut color.borrow_mut(),
                                );
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            (None, egui::Color32::from_rgb(22, 119, 255)),
        );

    app.get_by_role_and_label(Role::ComboBox, "Style").click();
    app.run_steps(3);
    app.get_by_label("Custom color").click();
    app.run_steps(3);
    app.get_by_label("Color format").click();
    app.run_steps(3);
    app.get_by_label("Default style");
    let rgb = app.get_by_role_and_label(Role::ListBoxOption, "RGB");
    assert!(rgb.rect().top() > app.get_by_label("Custom color").rect().bottom());
    capture(&mut app, "select", "96-nested-color-format");
    app.get_by_role_and_label(Role::ListBoxOption, "RGB")
        .click();
    app.run_steps(3);
    app.get_by_label("Default style");
    app.get_by_label("Color red");
    let outside = pos2(660.0, 540.0);
    app.event(Event::PointerMoved(outside));
    for pressed in [true, false] {
        app.event(Event::PointerButton {
            pos: outside,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        app.step();
    }
    app.run_steps(3);
    assert!(app.query_by_label("Default style").is_none());
    assert!(app.query_by_label("Color red").is_none());
}

/// Custom tag content keeps its remove target and the popup open.
#[test]
fn select_custom_tag_removes_without_toggling_popup() {
    let choices = [OptionItem {
        label: "Design",
        enabled: true,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, selected| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("tag-content"),
                    "Custom tags",
                    &choices,
                    SelectMode::Multiple(selected),
                    SelectOptions {
                        presentation: SelectPresentation {
                            default_open: true,
                            tag_render: Some(&|painter, rect, value| {
                                assert!(value.removable);
                                painter.rect_filled(
                                    rect.shrink(2.0),
                                    4,
                                    egui::Color32::from_rgb(235, 47, 150),
                                );
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            vec![0],
        );
    app.run_steps(3);
    let remove = app.get_by_label("Remove Design").rect();
    let shot = capture(&mut app, "select", "82-custom-tag-render");
    let point = remove.left_center() - egui::vec2(10.0, 0.0);
    assert_eq!(
        shot.get_pixel(point.x as u32, point.y as u32).0,
        [235, 47, 150, 255]
    );
    app.get_by_label("Remove Design").click();
    app.run_steps(3);
    assert!(app.state().is_empty());
    app.get_by_label("Design");
    app.get_by_role_and_label(Role::ComboBox, "Custom tags")
        .click();
    app.run_steps(3);
    assert!(app.query_by_label("Design").is_none());
}

/// Search a single-value tree by label, skip disabled results, then clear its selection.
#[test]
fn tree_select_filters_and_clears_a_single_value() {
    let queries = std::cell::RefCell::new(Vec::new());
    let leaves = [
        Branch {
            label: "Berlin West",
            children: &[],
        },
        Branch {
            label: "Berlin Center",
            children: &[],
        },
        Branch {
            label: "Hamburg",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Germany",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, path| {
                paint_fixture_background(ui);
                tree_select_with(
                    ui,
                    egui::Id::unique("searchable-tree"),
                    "Destination",
                    &roots,
                    TreeSelectValue::One(path),
                    TreeSelectOptions {
                        placeholder: Some("Select a place"),
                        allow_clear: true,
                        show_search: true,
                        node_enabled: Some(&|path| path != [0, 0]),
                        presentation: SelectPresentation {
                            on_search: Some(&|query| queries.borrow_mut().push(query.to_owned())),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Destination")
        .click();
    app.run_steps(3);
    app.get_by_label("Search Destination").type_text("berlin");
    app.run_steps(3);
    assert!(
        app.get_by_label("Berlin West")
            .accesskit_node()
            .is_disabled()
    );
    assert!(app.query_by_label("Hamburg").is_none());
    capture(&mut app, "tree-select", "96-single-search-disabled");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 1]);
    assert_eq!(*queries.borrow(), ["berlin"]);
    app.get_by_label("Clear Destination").click();
    app.run_steps(3);
    assert!(app.state().is_empty());
}

/// Checkable TreeSelect keeps a caller-configured search after toggling a result.
#[test]
fn tree_select_checkable_keeps_search_and_honors_popup_geometry() {
    use std::{cell::RefCell, collections::BTreeSet};

    let leaves = [
        Branch {
            label: "Berlin",
            children: &[],
        },
        Branch {
            label: "Hamburg",
            children: &[],
        },
        Branch {
            label: "Bern",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Cities",
        children: &leaves,
    }];
    let queries = RefCell::new(Vec::new());
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, checked| {
                paint_fixture_background(ui);
                tree_select_checkable(
                    ui,
                    egui::Id::unique("checked-search"),
                    "Checked cities",
                    &roots,
                    checked,
                    TreeSelectCheckOptions {
                        auto_clear_search: false,
                        popup_width: Some(320.0),
                        list_height: 88.0,
                        not_found: "No matching cities",
                        on_search: Some(&|query| queries.borrow_mut().push(query.to_owned())),
                        ..Default::default()
                    },
                );
            },
            BTreeSet::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Checked cities")
        .click();
    app.run_steps(3);
    app.get_by_label("Search Checked cities").type_text("ber");
    app.run_steps(3);
    assert_eq!(*queries.borrow(), ["ber"]);
    assert!(
        app.get_by_role_and_label(Role::TreeItem, "Berlin")
            .rect()
            .width()
            > 210.0
    );
    assert!(app.query_by_label("Check Hamburg").is_none());
    app.get_by_label("Check Berlin").click();
    app.run_steps(3);
    assert_eq!(app.state(), &BTreeSet::from([vec![0, 0]]));
    assert_eq!(
        app.get_by_label("Search Checked cities")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("ber"),
    );
    app.get_by_label("Check Bern");
    capture(&mut app, "tree-select", "99-preserved-search");
    app.get_by_label("Search Checked cities").type_text("x");
    app.run_steps(3);
    app.get_by_value("No matching cities");
    assert_eq!(*queries.borrow(), ["ber", "berx"]);
}

/// Tree exposes controlled expansion and branch selection as separate interactions.
#[test]
fn tree_controls_expansion_and_branch_selection() {
    use std::collections::BTreeSet;

    let leaves = [
        Branch {
            label: "Release",
            children: &[],
        },
        Branch {
            label: "Archived",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Projects",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (value, expanded)| {
                paint_fixture_background(ui);
                tree_with(
                    ui,
                    egui::Id::unique("configured-tree"),
                    &roots,
                    value,
                    Some(expanded),
                    TreeOptions {
                        block_node: true,
                        select_branches: true,
                        show_line: true,
                        node_enabled: Some(&|path| path != [0, 1]),
                        node_icon: Some(&|path| {
                            OfficialIcon::find(
                                if path.len() == 1 {
                                    "folder-open"
                                } else {
                                    "file"
                                },
                                IconStyle::Outlined,
                            )
                        }),
                        ..Default::default()
                    },
                );
            },
            (Vec::new(), BTreeSet::from([vec![0]])),
        );
    assert!(app.get_by_label("Archived").accesskit_node().is_disabled());
    assert!(app.get_by_label("Release").rect().width() > 500.0);
    app.get_by_label("Projects").click();
    app.run_steps(3);
    assert_eq!(app.state().0, [0]);
    assert!(app.state().1.contains(&vec![0]));
    capture(&mut app, "tree", "30-controlled-line-icons");
    app.get_by_label("Collapse Projects").click();
    app.run_steps(3);
    assert!(app.state().1.is_empty());
    assert!(app.query_by_label("Release").is_none());
    app.state_mut().1.insert(vec![0]);
    app.step();
    app.get_by_label("Release");
}

/// Navigate a virtualized Tree with one focus target. Example: End reveals the last row.
#[test]
fn tree_keyboard_controls_expansion_selection_and_virtual_scroll() {
    use std::collections::BTreeSet;

    let labels = (0..3_000)
        .map(|index| format!("Leaf {index:04}"))
        .collect::<Vec<_>>();
    let children = labels
        .iter()
        .map(|label| Branch {
            label,
            children: &[],
        })
        .collect::<Vec<_>>();
    let branches = [Branch {
        label: "Projects",
        children: &children,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (selected, expanded)| {
                paint_fixture_background(ui);
                egui::ScrollArea::vertical()
                    .max_height(150.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().scroll.fade.strength = 0.0;
                        tree_with(
                            ui,
                            egui::Id::unique("keyboard-tree"),
                            &branches,
                            selected,
                            Some(expanded),
                            TreeOptions {
                                select_branches: true,
                                node_enabled: Some(&|path| path != [0, 1]),
                                ..Default::default()
                            },
                        );
                    });
            },
            (Vec::new(), BTreeSet::new()),
        );
    app.get_by_role(Role::Tree).focus();
    app.run_steps(3);
    app.key_press(Key::ArrowRight);
    app.run_steps(3);
    assert!(app.state().1.contains(&vec![0]));
    app.key_press(Key::ArrowRight);
    app.run_steps(3);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state().0, [0, 0]);
    app.key_press(Key::ArrowDown);
    app.run_steps(3);
    app.key_press(Key::Space);
    app.run_steps(3);
    assert_eq!(app.state().0, [0, 0]);
    assert!(app.get_by_label("Leaf 0001").accesskit_node().is_disabled());
    assert!(app.query_by_label("Leaf 2999").is_none());
    app.key_press(Key::End);
    app.run_steps(4);
    let last = app.get_by_label("Leaf 2999");
    assert!(last.rect().bottom() <= 160.0);
    assert!(app.query_by_label("Leaf 0001").is_none());
    assert!(last.is_focused());
    capture(&mut app, "tree", "51-keyboard-virtual-end");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state().0, [0, 2_999]);
    app.key_press(Key::ArrowLeft);
    app.run_steps(3);
    app.get_by_label("Collapse Projects");
    app.key_press(Key::ArrowLeft);
    app.run_steps(3);
    assert!(app.state().1.is_empty());
    assert!(app.query_by_label("Leaf 0000").is_none());
    assert!(app.get_by_label("Projects").is_focused());
    capture(&mut app, "tree", "52-keyboard-virtual-collapsed");
}

/// Toggle linked checks from the focused row while preserving disabled children.
#[test]
fn checkable_tree_keyboard_toggles_linked_checks() {
    use std::collections::BTreeSet;
    let children = [
        Branch {
            label: "Release",
            children: &[],
        },
        Branch {
            label: "Protected",
            children: &[],
        },
    ];
    let root = [Branch {
        label: "Projects",
        children: &children,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, checked| {
                paint_fixture_background(ui);
                tree_checkable(
                    ui,
                    egui::Id::unique("keyboard-checkable"),
                    &root,
                    checked,
                    TreeCheckConfig {
                        node_state: Some(&|path| {
                            if path == [0, 1] {
                                TreeNodeCheckState::CheckboxDisabled
                            } else {
                                TreeNodeCheckState::Enabled
                            }
                        }),
                        ..Default::default()
                    },
                );
            },
            BTreeSet::new(),
        );
    app.get_by_role(Role::Tree).focus();
    app.run_steps(3);
    app.key_press(Key::Enter);
    app.run_steps(3);
    app.get_by_label("Collapse Projects");
    assert!(app.state().is_empty());
    app.key_press(Key::Space);
    app.run_steps(3);
    assert_eq!(app.state(), &BTreeSet::from([vec![0, 0]]));
    app.key_press(Key::End);
    app.run_steps(3);
    assert!(
        app.get_by_role_and_label(Role::TreeItem, "Protected")
            .is_focused()
    );
    app.key_press(Key::Space);
    app.run_steps(3);
    assert_eq!(app.state(), &BTreeSet::from([vec![0, 0]]));
    capture(&mut app, "tree", "55-keyboard-checkable-protected");
    app.key_press(Key::ArrowUp);
    app.run_steps(3);
    app.key_press(Key::Space);
    app.run_steps(3);
    assert!(app.state().is_empty());
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &BTreeSet::from([vec![0, 0]]));
    app.key_press(Key::Home);
    app.run_steps(3);
    app.key_press(Key::Enter);
    app.run_steps(3);
    app.get_by_label("Expand Projects");
    assert!(app.query_by_label("Check Release").is_none());
}

/// AutoComplete skips disabled options and inserts its independent value. Example: Munich → MUC.
#[test]
fn autocomplete_field_and_value_options() {
    let options = [
        CompletionOption {
            label: "München disabled",
            value: "ignored",
            enabled: false,
        },
        CompletionOption {
            label: "München airport",
            value: "MUC",
            enabled: true,
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, text| {
                paint_fixture_background(ui);
                auto_complete_with(
                    ui,
                    "Airport",
                    text,
                    &options,
                    CompletionOptions {
                        placeholder: "City",
                        size: Some(Size::Large),
                        variant: Some(InputVariant::Filled),
                        status: InputStatus::Warning,
                        allow_clear: true,
                        default_active_first: false,
                        backfill: true,
                        ..Default::default()
                    },
                );
            },
            String::new(),
        );
    app.get_by_role_and_label(Role::TextInput, "Airport")
        .click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::TextInput, "Airport")
        .type_text("Mün");
    app.run_steps(3);
    capture(&mut app, "auto-complete", "20-field-options");
    assert!(
        app.get_by_label("München disabled")
            .accesskit_node()
            .is_disabled()
    );
    app.key_press(Key::ArrowDown);
    app.run_steps(2);
    assert_eq!(app.state(), "Mün");
    assert_eq!(
        app.get_by_role_and_label(Role::TextInput, "Airport")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("MUC"),
    );
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), "MUC");
    app.get_by_label("Clear Airport").click();
    app.run_steps(3);
    assert!(app.state().is_empty());
}

/// Drive a custom textarea and distinguish value, query, and option events. Example: `ab` → `abab`.
#[test]
fn autocomplete_custom_editor_distinguishes_queries_and_choices() {
    use std::cell::RefCell;

    let events = RefCell::new(Vec::new());
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                let items = [
                    CompletionOption {
                        label: "ab",
                        value: "ab",
                        enabled: true,
                    },
                    CompletionOption {
                        label: "abab suggestion",
                        value: "abab",
                        enabled: true,
                    },
                    CompletionOption {
                        label: "ababab suggestion",
                        value: "ababab",
                        enabled: true,
                    },
                ];
                auto_complete_with(
                    ui,
                    "Custom input",
                    value,
                    &items,
                    CompletionOptions {
                        input: Some(&|input| {
                            input
                                .textarea_height(50.0)
                                .width(200.0)
                                .placeholder("input here")
                        }),
                        on_change: Some(&|value| {
                            events.borrow_mut().push(format!("change {value}"))
                        }),
                        on_search: Some(&|query| {
                            events.borrow_mut().push(format!("search {query}"))
                        }),
                        on_select: Some(&|option| {
                            events
                                .borrow_mut()
                                .push(format!("select {} {}", option.value, option.label))
                        }),
                        ..Default::default()
                    },
                );
            },
            String::new(),
        );
    let input_role = Role::MultilineTextInput;
    app.get_by_role_and_label(input_role, "Custom input")
        .click();
    app.run_steps(3);
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "a".to_owned(),
        active_range_chars: Some(0..1),
    }));
    app.run_steps(3);
    assert_eq!(*events.borrow(), ["change a", "search a"]);
    app.get_by_role_and_label(Role::ListBoxOption, "ab");
    app.event(Event::Ime(ImeEvent::Commit("a".to_owned())));
    app.run_steps(3);
    app.key_press(Key::ArrowDown);
    app.run_steps(2);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), "abab");
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
    assert_eq!(
        *events.borrow(),
        [
            "change a",
            "search a",
            "change abab",
            "select abab abab suggestion"
        ]
    );

    app.key_press(Key::Backspace);
    app.key_press(Key::Backspace);
    app.run_steps(3);
    let field = app.get_by_role_and_label(input_role, "Custom input");
    assert!(field.is_focused());
    assert_eq!(field.rect().width(), 200.0);
    assert_eq!(field.rect().height(), 50.0);
    let first = app.get_by_role_and_label(Role::ListBoxOption, "ab");
    assert_eq!(first.rect().top() - field.rect().bottom(), 8.0);
    let last = app.get_by_role_and_label(Role::ListBoxOption, "ababab suggestion");
    assert_eq!(last.rect().top() - first.rect().top(), 64.0);
    capture(&mut app, "auto-complete", "23-custom-multiline-options");
    app.get_by_role_and_label(Role::ListBoxOption, "ab").click();
    app.run_steps(3);
    assert_eq!(app.state(), "ab");
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
    assert_eq!(
        &events.borrow()[4..],
        [
            "change aba",
            "search aba",
            "change ab",
            "search ab",
            "select ab ab"
        ]
    );
}

/// Update the Gallery's generated options from a committed query. Example: `ab` shows `ababab`.
#[test]
fn autocomplete_gallery_repeats_custom_queries() {
    let mut app = gallery("auto-complete");
    let custom = "Custom input";
    app.get_by_role_and_label(Role::MultilineTextInput, custom)
        .click();
    app.run_steps(3);
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
    app.get_by_role_and_label(Role::MultilineTextInput, custom)
        .type_text("ab");
    app.run_steps(3);
    for value in ["ab", "abab", "ababab"] {
        app.get_by_role_and_label(Role::ListBoxOption, value);
    }
    capture(&mut app, "auto-complete", "24-custom-textarea-gallery");
    click(&mut app, "ababab");
    assert_eq!(
        app.get_by_role_and_label(Role::MultilineTextInput, custom)
            .accesskit_node()
            .value()
            .as_deref(),
        Some("ababab"),
    );
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
}

/// AutoComplete forwards typed queries, virtualizes returned options, and asks the caller to close.
#[test]
fn autocomplete_controls_virtual_remote_choices() {
    use std::cell::RefCell;

    let labels = (0..10_000)
        .map(|index| format!("Result {index:05}"))
        .collect::<Vec<_>>();
    let items = labels
        .iter()
        .map(|label| CompletionOption {
            label,
            value: label,
            enabled: true,
        })
        .collect::<Vec<_>>();
    let queries = RefCell::new(Vec::new());
    let opens = RefCell::new(Vec::new());
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (value, open, available)| {
                paint_fixture_background(ui);
                auto_complete_with(
                    ui,
                    "Remote autocomplete",
                    value,
                    if *available { &items } else { &[] },
                    CompletionOptions {
                        open: Some(*open),
                        unfiltered: true,
                        popup_width: Some(320.0),
                        on_search: Some(&|value| queries.borrow_mut().push(value.to_owned())),
                        on_open_change: Some(&|open| opens.borrow_mut().push(open)),
                        ..Default::default()
                    },
                );
            },
            (String::new(), true, false),
        );
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
    app.state_mut().2 = true;
    app.run_steps(3);
    let first = app.get_by_label("Result 00000").rect();
    assert!(first.width() > 280.0);
    assert!(app.query_by_label("Result 09999").is_none());
    app.get_by_label("Remote autocomplete").click();
    app.run_steps(3);
    app.get_by_label("Remote autocomplete")
        .type_text("server query");
    app.run_steps(3);
    assert_eq!(*queries.borrow(), ["server query"]);
    app.key_press(Key::ArrowUp);
    app.run_steps(3);
    app.get_by_label("Result 09999");
    assert!(app.query_by_label("Result 00000").is_none());
    capture(&mut app, "auto-complete", "85-virtual-remote-results");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state().0, "Result 09999");
    assert_eq!(*queries.borrow(), ["server query"]);
    assert_eq!(*opens.borrow(), [false]);
    app.state_mut().1 = false;
    app.run_steps(3);
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
}

/// Check the documented basic, email, filter, validation, variant and clear examples.
#[test]
fn autocomplete_official_field_examples() {
    use std::cell::RefCell;
    let events = RefCell::new(Vec::new());
    for (case, names, screenshot) in [
        ("basic", &["Basic", "Controlled"][..], "30-basic-keyboard"),
        ("options", &["Email"][..], "32-email-options"),
        ("street", &["Street"][..], "34-case-insensitive"),
        ("status", &["Error", "Warning"][..], "36-validation-status"),
        (
            "variant",
            &["outlined", "filled", "borderless", "underlined"][..],
            "38-field-variants",
        ),
        (
            "clear",
            &["UnClearable", "Customized clear icon"][..],
            "40-custom-clear",
        ),
    ] {
        let mut app = Harness::builder()
            .with_size([740.0, 360.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, values| {
                    paint_fixture_background(ui);
                    for (&name, (value, query)) in names.iter().zip(values) {
                        let labels = match case {
                            "street" => ["Burns Bay Road", "Downing Street", "Wall Street"]
                                .map(str::to_owned)
                                .to_vec(),
                            "options" if !query.is_empty() && !query.contains('@') => {
                                ["gmail.com", "163.com", "qq.com"]
                                    .map(|domain| format!("{query}@{domain}"))
                                    .to_vec()
                            }
                            "options" => Vec::new(),
                            _ if query.is_empty() => Vec::new(),
                            _ => (1..=3).map(|n| query.repeat(n)).collect(),
                        };
                        let items = labels
                            .iter()
                            .map(|label| CompletionOption {
                                label,
                                value: label,
                                enabled: true,
                            })
                            .collect::<Vec<_>>();
                        let next = RefCell::new(None);
                        auto_complete_with(
                            ui,
                            name,
                            value,
                            &items,
                            CompletionOptions {
                                variant: match name {
                                    "filled" => Some(InputVariant::Filled),
                                    "borderless" => Some(InputVariant::Borderless),
                                    "underlined" => Some(InputVariant::Underlined),
                                    _ => None,
                                },
                                status: match name {
                                    "Error" => InputStatus::Error,
                                    "Warning" => InputStatus::Warning,
                                    _ => InputStatus::Normal,
                                },
                                input: Some(&|input| {
                                    let input = input.width(200.0);
                                    if name == "Customized clear icon" {
                                        input.allow_clear_icon(
                                            "Clear custom",
                                            OfficialIcon::find("close-square", IconStyle::Filled)
                                                .unwrap(),
                                        )
                                    } else {
                                        input
                                    }
                                }),
                                on_search: Some(&|term| *next.borrow_mut() = Some(term.to_owned())),
                                on_select: Some(&|item| {
                                    events.borrow_mut().push((name, item.value.to_owned()))
                                }),
                                ..Default::default()
                            },
                        );
                        if let Some(text) = next.into_inner() {
                            *query = text;
                            ui.ctx().request_repaint();
                        }
                        ui.add_space(12.0);
                    }
                },
                names
                    .iter()
                    .map(|name| {
                        (
                            match *name {
                                "UnClearable" => "keep",
                                "Customized clear icon" => "clear",
                                _ => "",
                            }
                            .to_owned(),
                            String::new(),
                        )
                    })
                    .collect::<Vec<_>>(),
            );
        if case == "clear" {
            let field = app.get_by_role_and_label(Role::TextInput, names[1]);
            field.click();
            app.run_steps(3);
            assert!(app.query_by_label("Clear UnClearable").is_none());
            capture(&mut app, "auto-complete", screenshot);
            app.get_by_label("Clear custom").click();
            app.run_steps(3);
            assert_eq!(app.state()[0].0, "keep");
            assert!(app.state()[1].0.is_empty());
            continue;
        }
        if case == "variant" {
            capture(&mut app, "auto-complete", screenshot);
        }
        for (index, &name) in names.iter().enumerate() {
            let field = app.get_by_role_and_label(Role::TextInput, name);
            field.click();
            app.run_steps(3);
            let (query, first, present, expected) = match case {
                "options" => ("ada", "ada@gmail.com", "ada@qq.com", "ada@163.com"),
                "street" => ("bAY", "Burns Bay Road", "Burns Bay Road", "Burns Bay Road"),
                _ => ("ab", "ab", "ababab", "abab"),
            };
            app.get_by_role_and_label(Role::TextInput, name)
                .type_text(query);
            app.run_steps(4);
            app.get_by_role_and_label(Role::ListBoxOption, first);
            app.get_by_role_and_label(Role::ListBoxOption, present);
            if case == "street" {
                assert!(app.query_by_label("Downing Street").is_none());
            }
            if index == 0 && case != "variant" {
                capture(&mut app, "auto-complete", screenshot);
            }
            if case != "street" {
                app.key_press(Key::ArrowDown);
                app.run_steps(3);
            }
            app.key_press(Key::Enter);
            app.run_steps(3);
            assert_eq!(app.state()[index].0, expected);
            assert_eq!(
                events
                    .borrow()
                    .last()
                    .map(|(name, value)| (*name, value.as_str())),
                Some((name, expected))
            );
            if case == "options" {
                app.get_by_role_and_label(Role::TextInput, name)
                    .type_text("x");
                app.run_steps(4);
                assert!(app.query_by_role(Role::ListBoxOption).is_none());
            }
        }
    }
}

/// Exercise grouped suggestions, custom result content, and per-popup styles.
#[test]
fn autocomplete_official_rich_examples() {
    use egui_antd::{CompletionLink, CompletionPopupStyle, CompletionSearchButton};
    use std::cell::RefCell;

    for (case, name, width, screenshot) in [
        ("groups", "Libraries", 210.0, "46-certain-category"),
        ("results", "Lookup", 260.0, "48-uncertain-category"),
        ("style", "Object styles", 200.0, "42-semantic-popup"),
        (
            "filled",
            "Function styles",
            200.0,
            "50-semantic-popup-filled",
        ),
    ] {
        let submits = RefCell::new(Vec::new());
        let links = RefCell::new(Vec::new());
        let mut app = Harness::builder()
            .with_size([740.0, 360.0])
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, value| {
                    paint_fixture_background(ui);
                    let labels: &[(&str, &str)] = match case {
                        "groups" => &[
                            ("AntDesign", "AntDesign"),
                            ("AntDesign UI", "AntDesign UI"),
                            ("AntDesign UI FAQ", "AntDesign UI FAQ"),
                            ("AntDesign FAQ", "AntDesign FAQ"),
                            ("AntDesign design language", "AntDesign design language"),
                        ],
                        "results" if !value.is_empty() => &[
                            ("Found antd on antd0", "antd0"),
                            ("Found antd on antd1", "antd1"),
                        ],
                        "results" => &[],
                        _ => &[
                            ("Burnaby", "Burnaby"),
                            ("Seattle", "Seattle"),
                            ("Los Angeles", "Los Angeles"),
                            ("San Francisco", "San Francisco"),
                            ("Meet student", "Meet student"),
                        ],
                    };
                    let items = labels
                        .iter()
                        .map(|&(label, value)| CompletionOption {
                            label,
                            value,
                            enabled: true,
                        })
                        .collect::<Vec<_>>();
                    let groups = [
                        SelectGroup {
                            label: "Libraries",
                            start: 0,
                            end: 2,
                        },
                        SelectGroup {
                            label: "Solutions",
                            start: 2,
                            end: 4,
                        },
                        SelectGroup {
                            label: "Articles",
                            start: 4,
                            end: 5,
                        },
                    ];
                    let theme = Theme::current(ui);
                    let font = ThemeMetrics::current(ui).font(Size::Middle);
                    auto_complete_with(
                        ui,
                        name,
                        value,
                        &items,
                        CompletionOptions {
                            unfiltered: true,
                            input: Some(&|input| {
                                let input = input.width(width);
                                if matches!(case, "style" | "filled") {
                                    input.corner_radius(4)
                                } else {
                                    input
                                }
                            }),
                            variant: (case == "filled").then_some(InputVariant::Filled),
                            groups: if case == "groups" { &groups } else { &[] },
                            popup_width: (case == "groups").then_some(500.0),
                            size: matches!(case, "groups" | "results").then_some(Size::Large),
                            search_button: matches!(case, "groups" | "results").then_some(
                                CompletionSearchButton {
                                    label: "Search",
                                    primary: case == "results",
                                    on_submit: &|value| submits.borrow_mut().push(value.to_owned()),
                                },
                            ),
                            group_link: (case == "groups").then_some(&|_| CompletionLink {
                                label: "more",
                                href: "https://www.google.com/search?q=antd",
                                offset: None,
                            }),
                            option_link: (case == "results").then_some(
                                &|option: CompletionOption<'_>| {
                                    Some(CompletionLink {
                                        label: if option.value == "antd0" {
                                            "antd0"
                                        } else {
                                            "antd1"
                                        },
                                        href: "https://s.taobao.com/search?q=antd",
                                        offset: Some(96.0),
                                    })
                                },
                            ),
                            popup_style: if matches!(case, "style" | "filled") {
                                CompletionPopupStyle {
                                    border: Some(egui::Stroke::new(
                                        1.0,
                                        if case == "filled" {
                                            egui::Color32::from_gray(204)
                                        } else {
                                            egui::Color32::from_rgb(24, 144, 255)
                                        },
                                    )),
                                    list_fill: Some(egui::Color32::from_gray(242)),
                                    option_color: Some(egui::Color32::from_gray(39)),
                                }
                            } else {
                                Default::default()
                            },
                            option_render: matches!(case, "groups" | "results").then_some(
                                &|painter: &egui::Painter,
                                  rect: egui::Rect,
                                  option: CompletionOption<'_>| {
                                    painter.text(
                                        rect.left_center(),
                                        egui::Align2::LEFT_CENTER,
                                        if case == "results" {
                                            "Found antd on "
                                        } else {
                                            option.label
                                        },
                                        font.clone(),
                                        theme.text,
                                    );
                                    let count = if case == "groups" {
                                        "10,000"
                                    } else {
                                        "128 results"
                                    };
                                    painter.text(
                                        rect.right_center(),
                                        egui::Align2::RIGHT_CENTER,
                                        count,
                                        font.clone(),
                                        theme.text,
                                    );
                                },
                            ),
                            ..Default::default()
                        },
                    );
                    ui.output(|output| {
                        links
                            .borrow_mut()
                            .extend(output.commands.iter().filter_map(|command| match command {
                                egui::OutputCommand::OpenUrl(url) => Some(url.url.clone()),
                                _ => None,
                            }));
                    });
                },
                String::new(),
            );
        app.get_by_role_and_label(Role::TextInput, name).click();
        app.run_steps(3);
        if case == "results" {
            app.get_by_role_and_label(Role::TextInput, name)
                .type_text("antd");
            app.run_steps(3);
            app.get_by_role_and_label(Role::Button, "Search").click();
            app.run_steps(3);
            assert_eq!(*submits.borrow(), ["antd"]);
            assert!(
                app.get_by_role_and_label(Role::TextInput, name)
                    .is_focused()
            );
            app.get_by_role_and_label(Role::ListBoxOption, "Found antd on antd1");
        } else if case == "groups" {
            app.get_by_role_and_label(Role::Heading, "Solutions");
            app.get_by_role_and_label(Role::Heading, "Articles");
            assert!(app.get_by_label("AntDesign").rect().width() > 480.0);
        }
        capture(&mut app, "auto-complete", screenshot);
        if case == "groups" {
            let link = app
                .get_all_by_label("more")
                .find(|node| node.accesskit_node().role() == Role::Link)
                .unwrap();
            link.click();
            app.run_steps(3);
            assert!(app.state().is_empty());
            assert!(
                links
                    .borrow()
                    .iter()
                    .any(|url| url == "https://www.google.com/search?q=antd")
            );
            app.get_by_role_and_label(Role::TextInput, name).focus();
            app.run_steps(3);
        }
        if matches!(case, "groups" | "results") {
            app.key_press(Key::ArrowDown);
            app.run_steps(3);
        }
        if case == "groups" {
            app.key_press(Key::ArrowDown);
            app.run_steps(3);
        }
        app.key_press(Key::Enter);
        app.run_steps(3);
        assert_eq!(
            app.state(),
            match case {
                "groups" => "AntDesign UI FAQ",
                "results" => "antd1",
                _ => "Burnaby",
            }
        );
        assert!(app.query_by_role(Role::ListBoxOption).is_none());
        if case == "results" {
            *app.state_mut() = "antd".to_owned();
            app.run_steps(3);
            app.get_by_role_and_label(Role::Link, "antd0").click();
            app.run_steps(3);
            assert_eq!(app.state(), "antd0");
            assert!(
                links
                    .borrow()
                    .iter()
                    .any(|url| url == "https://s.taobao.com/search?q=antd")
            );
        }
    }
}

/// Match Chrome's IME callback sequence and accept the latest delayed suggestion reply.
#[test]
fn autocomplete_async_ime_uses_current_results() {
    use std::cell::RefCell;
    let queries = RefCell::new(Vec::new());
    let events = RefCell::new(Vec::new());
    let mut app = Harness::builder()
        .with_size([740.0, 360.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(|ctx| {
            ui::configure_gallery_fonts(ctx);
            #[cfg(target_os = "macos")]
            if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Hiragino Sans GB.ttc") {
                ctx.add_font(egui::FontInsert::new(
                    "CJK",
                    egui::FontData::from_owned(bytes),
                    vec![egui::InsertFontFamily {
                        family: egui::FontFamily::Proportional,
                        priority: egui::FontPriority::Lowest,
                    }],
                ));
            }
            ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        })
        .build_ui_state(
            |ui, (value, result)| {
                paint_fixture_background(ui);
                let options = (1..=3)
                    .map(|count| result.repeat(count))
                    .collect::<Vec<_>>();
                let items = options
                    .iter()
                    .map(|label| CompletionOption {
                        label,
                        value: label,
                        enabled: true,
                    })
                    .collect::<Vec<_>>();
                auto_complete_with(
                    ui,
                    "Remote",
                    value,
                    if result.is_empty() { &[] } else { &items },
                    CompletionOptions {
                        input: Some(&|input| input.width(200.0)),
                        unfiltered: true,
                        on_change: Some(&|value| {
                            events.borrow_mut().push(("change", value.to_owned()))
                        }),
                        on_search: Some(&|query| {
                            queries.borrow_mut().push(query.to_owned());
                            events.borrow_mut().push(("search", query.to_owned()));
                        }),
                        on_select: Some(&|option| {
                            events
                                .borrow_mut()
                                .push(("select", option.value.to_owned()))
                        }),
                        ..Default::default()
                    },
                );
            },
            (String::new(), String::new()),
        );
    app.get_by_role_and_label(Role::TextInput, "Remote").click();
    app.run_steps(3);
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "n".into(),
        active_range_chars: Some(0..1),
    }));
    app.run_steps(3);
    assert_eq!(*queries.borrow(), ["n"]);
    app.state_mut().1 = "n".into();
    app.run_steps(3);
    app.get_by_label("nn");
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "n".into(),
        active_range_chars: Some(0..0),
    }));
    app.key_press(Key::ArrowDown);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(*queries.borrow(), ["n"]);
    assert_eq!(app.state().0, "n");
    assert!(
        app.get_by_role_and_label(Role::TextInput, "Remote")
            .is_focused()
    );
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "ni".into(),
        active_range_chars: Some(0..2),
    }));
    app.run_steps(3);
    app.event(Event::Ime(ImeEvent::Commit("你".into())));
    app.run_steps(3);
    for text in ["h", "ha"] {
        app.event(Event::Ime(ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: Some(0..text.len()),
        }));
        app.run_steps(3);
    }
    app.event(Event::Ime(ImeEvent::Commit("好".into())));
    app.run_steps(3);
    let expected = ["n", "ni", "你", "你h", "你ha", "你好"];
    assert_eq!(*queries.borrow(), expected);
    assert_eq!(app.state().0, "你好");
    for reply in ["你好", "你"] {
        if queries.borrow().last().is_some_and(|query| query == reply) {
            app.state_mut().1 = reply.to_owned();
        }
    }
    app.run_steps(3);
    app.get_by_label("你好你好你好");
    assert!(app.query_by_label("你你你").is_none());
    capture(&mut app, "auto-complete", "44-async-ime");
    app.key_press(Key::ArrowDown);
    app.run_steps(3);
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state().0, "你好你好");
    assert_eq!(*queries.borrow(), expected);
    let mut expected_events = expected
        .into_iter()
        .flat_map(|value| [("change", value.to_owned()), ("search", value.to_owned())])
        .collect::<Vec<_>>();
    expected_events.extend([
        ("change", "你好你好".to_owned()),
        ("select", "你好你好".to_owned()),
    ]);
    assert_eq!(*events.borrow(), expected_events);
}

/// Mentions opens while asynchronous suggestions are pending, then honors read-only mode.
#[test]
fn mentions_loads_suggestions_and_respects_read_only() {
    use std::cell::RefCell;

    let items = [CompletionOption {
        label: "Project Owner",
        value: "owner",
        enabled: true,
    }];
    let queries = RefCell::new(Vec::new());
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (value, loading, read_only)| {
                paint_fixture_background(ui);
                mentions_with(
                    ui,
                    "Remote mentions",
                    value,
                    if *loading { &[] } else { &items },
                    MentionsOptions {
                        prefixes: &["#"],
                        loading: *loading,
                        read_only: *read_only,
                        on_search: Some(&|query, marker| {
                            queries
                                .borrow_mut()
                                .push((query.to_owned(), marker.to_owned()))
                        }),
                        ..Default::default()
                    },
                );
            },
            (String::new(), true, false),
        );
    app.get_by_label("Remote mentions").click();
    app.run_steps(3);
    app.get_by_label("Remote mentions").type_text("#own");
    app.run_steps(3);
    assert_eq!(*queries.borrow(), [("own".to_owned(), "#".to_owned())]);
    app.get_by_role_and_label(Role::ProgressIndicator, "Loading");
    app.key_press(Key::Enter);
    app.run_steps(2);
    assert_eq!(app.state().0, "#own");
    capture(&mut app, "mentions", "62-loading-suggestions");
    app.state_mut().1 = false;
    app.run_steps(3);
    app.get_by_label("Project Owner");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state().0, "#owner ");
    assert_eq!(queries.borrow().len(), 1);
    app.state_mut().2 = true;
    app.run_steps(3);
    app.get_by_label("Remote mentions").type_text(" #bad");
    app.run_steps(3);
    assert_eq!(app.state().0, "#owner ");
    assert_eq!(queries.borrow().len(), 1);
}

/// Mentions support alternative markers and separators. Example: `Task::+de` → `Task::+design::`.
#[test]
fn mentions_support_multiple_markers_and_custom_split() {
    let options = [CompletionOption {
        label: "Design",
        value: "design",
        enabled: true,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, text| {
                paint_fixture_background(ui);
                mentions_with(
                    ui,
                    "Assign",
                    text,
                    &options,
                    MentionsOptions {
                        prefixes: &["@", "+"],
                        split: "::",
                        rows: 2,
                        validate_search: Some(&|marker, term| marker == "+" && !term.is_empty()),
                        ..Default::default()
                    },
                );
            },
            String::new(),
        );
    app.get_by_role_and_label(Role::MultilineTextInput, "Assign")
        .click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::MultilineTextInput, "Assign")
        .type_text("Task::+de");
    app.run_steps(3);
    capture(&mut app, "mentions", "50-custom-markers");
    app.get_by_label("Design").click();
    app.run_steps(3);
    assert_eq!(app.state(), "Task::+design::");
}

/// Match names with spaces when using a custom delimiter. Example: `+Mary J` → `+Mary Jane|`.
#[test]
fn mentions_custom_split_accepts_spaces_and_keeps_adjacent_separators() {
    let items = [CompletionOption {
        label: "Mary Jane",
        value: "Mary Jane",
        enabled: true,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, text| {
                paint_fixture_background(ui);
                mentions_with(
                    ui,
                    "Assign",
                    text,
                    &items,
                    MentionsOptions {
                        prefixes: &["+"],
                        split: "|",
                        rows: 2,
                        ..Default::default()
                    },
                );
            },
            String::new(),
        );
    app.get_by_role_and_label(Role::MultilineTextInput, "Assign")
        .click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::MultilineTextInput, "Assign")
        .type_text("Task||+Mary J");
    app.run_steps(3);
    app.get_by_role_and_label(Role::ListBoxOption, "Mary Jane");
    capture(&mut app, "mentions", "63-custom-delimiter-spaced-name");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), "Task||+Mary Jane|");
    assert!(app.query_by_role(Role::ListBoxOption).is_none());
}

/// Grow to the maximum row count and select a mention at its scrolled marker.
#[test]
fn mentions_auto_size_and_navigate_scrolled_suggestions() {
    use std::cell::{Cell, RefCell};

    let items = [
        CompletionOption {
            label: "Ada Swift",
            value: "ada",
            enabled: true,
        },
        CompletionOption {
            label: "Archived",
            value: "archived",
            enabled: false,
        },
        CompletionOption {
            label: "Alex Rivera",
            value: "alex",
            enabled: true,
        },
    ];
    let rect = Cell::new(egui::Rect::NOTHING);
    let sizes = RefCell::new(Vec::new());
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                rect.set(
                    mentions_with(
                        ui,
                        "Discussion",
                        value,
                        &items,
                        MentionsOptions {
                            auto_size: Some(MentionsAutoSize {
                                min_rows: 2,
                                max_rows: Some(3),
                            }),
                            on_resize: Some(&|size| sizes.borrow_mut().push(size)),
                            ..Default::default()
                        },
                    )
                    .rect,
                );
            },
            String::new(),
        );
    let control = "Discussion";
    let min = rect.get().height();
    app.get_by_role_and_label(Role::MultilineTextInput, control)
        .click();
    app.run_steps(3);
    app.get_by_label(control)
        .type_text("A long line wraps when words repeat ".repeat(4).as_str());
    app.run_steps(3);
    let max = rect.get().height();
    assert_eq!(max - min, 22.0);

    app.key_press(Key::Enter);
    app.run_steps(2);
    assert!(app.state().ends_with('\n'));
    app.get_by_label(control).type_text("Further discussion");
    app.run_steps(2);
    app.key_press(Key::Enter);
    app.run_steps(2);
    app.get_by_label(control).type_text("@a");
    app.run_steps(4);
    assert_eq!(rect.get().height(), max);
    assert!(app.get_by_label("Archived").accesskit_node().is_disabled());
    let option = app.get_by_label("Ada Swift").rect();
    assert!(option.top() > rect.get().center().y);
    assert!(option.top() < rect.get().bottom() + 20.0);
    app.key_press(Key::ArrowDown);
    app.run_steps(3);
    capture(&mut app, "mentions", "60-auto-size-scrolled");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert!(app.state().ends_with("Further discussion\n @alex "));
    assert!(app.get_by_label(control).is_focused());
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert!(app.state().ends_with("@alex \n"));

    app.state_mut().clear();
    app.run_steps(3);
    assert_eq!(rect.get().height(), min);
    assert_eq!(
        sizes.borrow().iter().map(|size| size.y).collect::<Vec<_>>(),
        [min, max, min]
    );
    capture(&mut app, "mentions", "61-auto-size-minimum");
}

/// IME commits before mention selection, and Escape dismisses an empty list without adding a newline.
#[test]
fn mentions_routes_ime_escape_and_newline() {
    let items = [
        CompletionOption {
            label: "李明",
            value: "李",
            enabled: true,
        },
        CompletionOption {
            label: "林云",
            value: "林",
            enabled: true,
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
            ui::configure_gallery_fonts(ctx);
        })
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                mentions_with(ui, "Message", value, &items, MentionsOptions::default());
            },
            String::new(),
        );
    app.get_by_label("Message").click();
    app.run_steps(3);
    app.get_by_label("Message").type_text("@");
    app.run_steps(3);
    app.get_by_label("李明");
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "li".into(),
        active_range_chars: None,
    }));
    app.run_steps(2);
    assert!(app.query_by_label("李明").is_none());
    app.event(Event::Ime(ImeEvent::Commit("李".into())));
    app.run_steps(3);
    app.get_by_label("李明");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), "@李 ");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), "@李 \n");
    app.get_by_label("Message").type_text("@missing");
    app.run_steps(3);
    app.get_by_value("Not Found");
    app.key_press(Key::Escape);
    app.run_steps(3);
    assert!(app.query_by_value("Not Found").is_none());
    assert!(app.get_by_label("Message").is_focused());
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert!(app.state().ends_with("@missing\n"));
}

/// Hover reveals child options, and changeOnSelect commits the branch until a leaf is chosen.
#[test]
fn cascader_supports_hover_branch_commit_and_clear() {
    let leaves = [
        Branch {
            label: "Disabled leaf",
            children: &[],
        },
        Branch {
            label: "Enabled leaf",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Region",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, path| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("configured-cascade"),
                    "Filter",
                    &roots,
                    CascaderValue::Path(path),
                    CascaderOptions {
                        placeholder: Some("Pick a region"),
                        allow_clear: true,
                        change_on_select: true,
                        expand_on_hover: true,
                        node_enabled: Some(&|path| path != [0, 0]),
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_label("Filter").click();
    app.run_steps(3);
    app.get_by_label("Region").hover();
    app.run_steps(3);
    capture(&mut app, "cascader", "40-hover-preview");
    assert!(
        app.get_by_label("Disabled leaf")
            .accesskit_node()
            .is_disabled()
    );
    assert!(app.state().is_empty());
    app.get_by_label("Region").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0]);
    capture(&mut app, "cascader", "43-branch-commit");
    app.get_by_label("Enabled leaf").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 1]);
    app.get_by_label("Clear Filter").click();
    app.run_steps(3);
    assert!(app.state().is_empty());
}

/// Cascader search keeps the selected full path and honors a caller filter and result limit.
#[test]
fn cascader_filters_full_paths_and_commits_from_keyboard() {
    let queries = std::cell::RefCell::new(Vec::new());
    let leaves = [
        Branch {
            label: "North Office",
            children: &[],
        },
        Branch {
            label: "South Office",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Europe",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, path| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("search-cascader"),
                    "Workspace",
                    &roots,
                    CascaderValue::Path(path),
                    CascaderOptions {
                        show_search: true,
                        search_limit: Some(1),
                        on_search: Some(&|query| queries.borrow_mut().push(query.to_owned())),
                        search_filter: Some(&|term, labels| {
                            labels.last().is_some_and(|label| label.contains(term))
                        }),
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Workspace")
        .click();
    app.run_steps(3);
    app.get_by_label("Search Workspace").type_text("Office");
    app.run_steps(3);
    app.get_by_label("Europe / North Office");
    assert!(app.query_by_label("Europe / South Office").is_none());
    capture(&mut app, "cascader", "50-path-search");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 0]);
    assert_eq!(*queries.borrow(), ["Office"]);
    assert!(app.query_by_label("Search Workspace").is_none());
}

/// Filter linked choices and inherit disabled state. Example: selecting Regional Office checks both children.
#[test]
fn cascader_multiple_search_checks_parent_and_skips_disabled_paths() {
    let archived = [Branch {
        label: "Dublin",
        children: &[],
    }];
    let available = [
        Branch {
            label: "Berlin",
            children: &[],
        },
        Branch {
            label: "Paris",
            children: &[],
        },
    ];
    let branches = [
        Branch {
            label: "Regional Archive",
            children: &archived,
        },
        Branch {
            label: "Regional Office",
            children: &available,
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, checked| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("regional-paths"),
                    "Locations",
                    &branches,
                    CascaderValue::Checked(checked),
                    CascaderOptions {
                        show_search: true,
                        node_enabled: Some(&|path| path != [0]),
                        presentation: SelectPresentation {
                            auto_clear_search: false,
                            popup_width: Some(280.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            std::collections::BTreeSet::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Locations")
        .click();
    app.run_steps(3);
    let field = "Search Locations";
    app.get_by_label(field).type_text("rEgIoNaL");
    app.run_steps(3);
    let unavailable = "Regional Archive / Dublin";
    assert!(
        app.get_by_role_and_label(Role::ListBoxOption, unavailable)
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        app.get_by_label(&format!("Check {unavailable}"))
            .accesskit_node()
            .is_disabled()
    );
    app.get_by_label(unavailable).click();
    app.run_steps(3);
    assert!(app.state().is_empty());
    assert!(app.get_by_label(field).is_focused());
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(
        app.state(),
        &std::collections::BTreeSet::from([vec![1, 0], vec![1, 1]])
    );
    assert_eq!(
        app.get_by_label(field).accesskit_node().value().as_deref(),
        Some("rEgIoNaL")
    );
    assert_eq!(
        app.get_by_label("Check Regional Office")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True),
    );
    let office = app.get_by_label("Regional Office").rect();
    let paris = app.get_by_label("Regional Office / Paris").rect();
    assert_eq!(paris.top() - office.top(), 64.0);
    let shot = capture(&mut app, "cascader", "56-search-checked-parent");
    let tick = app.get_by_label("Check Regional Office / Paris").rect();
    let marker = tick.left_top() + egui::vec2(5.0, 5.0);
    assert_eq!(
        shot.get_pixel(marker.x as u32, marker.y as u32).0,
        [22, 119, 255, 255]
    );
    let archive = app.get_by_label(unavailable).rect();
    for (row, fill) in [
        (office, [230, 244, 255, 255]),
        (paris, [255, 255, 255, 255]),
        (archive, [255, 255, 255, 255]),
    ] {
        let point = row.right_center() - egui::vec2(16.0, 0.0);
        assert_eq!(shot.get_pixel(point.x as u32, point.y as u32).0, fill);
        let has_match_ink = ((row.top() as u32 + 4)..(row.bottom() as u32 - 4)).any(|y| {
            ((row.left() as u32 + 30)..(row.left() as u32 + 118)).any(|x| {
                let [red, green, blue, _] = shot.get_pixel(x, y).0;
                red >= 245 && (77..115).contains(&green) && (79..117).contains(&blue)
            })
        });
        assert!(has_match_ink, "expected red query highlights in {row:?}");
    }
    app.get_by_label("Check Regional Office / Paris").click();
    app.run_steps(3);
    assert_eq!(app.state(), &std::collections::BTreeSet::from([vec![1, 0]]));
    assert!(app.get_by_label(field).is_focused());
}

/// Embed single and linked-check Cascaders. Example: selecting a leaf keeps its columns visible.
#[test]
fn cascader_panel_keeps_columns_open_and_handles_disabled_state() {
    use std::collections::BTreeSet;

    use egui_antd::cascader_with;

    let destinations = [
        Branch {
            label: "West Lake",
            children: &[],
        },
        Branch {
            label: "City Museum",
            children: &[],
        },
    ];
    let cities = [Branch {
        label: "Hangzhou",
        children: &destinations,
    }];
    let roots = [
        Branch {
            label: "Zhejiang",
            children: &cities,
        },
        Branch {
            label: "Jiangsu",
            children: &[],
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (path, checked, disabled)| {
                paint_fixture_background(ui);
                let config = CascaderOptions {
                    enabled: !*disabled,
                    ..Default::default()
                };
                cascader_with(
                    ui,
                    egui::Id::unique("single-panel"),
                    "Destination",
                    &roots,
                    CascaderValue::Path(path),
                    CascaderOptions {
                        panel: true,
                        ..config
                    },
                );
                ui.add_space(8.0);
                cascader_with(
                    ui,
                    egui::Id::unique("multiple-panel"),
                    "Regions",
                    &roots[1..],
                    CascaderValue::Checked(checked),
                    CascaderOptions {
                        panel: true,
                        ..config
                    },
                );
                ui.add_space(8.0);
                cascader_with(
                    ui,
                    egui::Id::unique("empty-panel"),
                    "Empty destination",
                    &[],
                    CascaderValue::Path(&mut Vec::new()),
                    CascaderOptions {
                        panel: true,
                        ..config
                    },
                );
            },
            (Vec::new(), BTreeSet::new(), false),
        );
    assert!(app.query_by_role(Role::ComboBox).is_none());
    app.get_by_role_and_label(Role::ListBox, "Destination")
        .focus();
    app.run_steps(3);
    for key in [Key::ArrowDown, Key::ArrowRight, Key::ArrowRight, Key::Enter] {
        app.key_press(key);
        app.run_steps(3);
    }
    assert_eq!(app.state().0, [0, 0, 0]);
    app.get_by_label("West Lake");
    app.get_by_label("Check Jiangsu").click();
    app.run_steps(3);
    assert_eq!(app.state().1, BTreeSet::from([vec![0]]));
    app.get_by_label("City Museum").click();
    app.run_steps(3);
    assert_eq!(app.state().0, [0, 0, 1]);
    app.get_by_value("No data");
    capture(&mut app, "cascader", "72-inline-panel");

    app.state_mut().0 = vec![1];
    app.state_mut().2 = true;
    app.run_steps(3);
    assert!(app.query_by_label("Hangzhou").is_none());
    let disabled_root = app.get_by_label("Zhejiang");
    assert!(disabled_root.accesskit_node().is_disabled());
    disabled_root.click();
    app.run_steps(3);
    assert_eq!(app.state().0, [1]);
    capture(&mut app, "cascader", "73-inline-panel-disabled");
}

/// Virtual Cascader columns instantiate only viewport rows and reveal a far keyboard target.
#[test]
fn cascader_virtualizes_large_columns_and_wraps_to_last_option() {
    use std::cell::Cell;

    let labels = (0..10_000)
        .map(|index| format!("Option {index:05}"))
        .collect::<Vec<_>>();
    let branches = labels
        .iter()
        .map(|label| Branch {
            label,
            children: &[],
        })
        .collect::<Vec<_>>();
    let visited = Cell::new(0);
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, path| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("large-cascader"),
                    "Large Cascader",
                    &branches,
                    CascaderValue::Path(path),
                    CascaderOptions {
                        column_width: Some(180.0),
                        node_enabled: Some(&|_| {
                            visited.set(visited.get() + 1);
                            true
                        }),
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Large Cascader")
        .click();
    app.run_steps(3);
    app.get_by_label("Option 00000");
    assert!(app.query_by_label("Option 09999").is_none());
    assert!((1..65).contains(&visited.get()));
    app.key_press(Key::ArrowUp);
    app.run_steps(3);
    app.get_by_label("Option 09999");
    capture(&mut app, "cascader", "82-keyboard-large-column");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &[9_999]);
}

/// Tree renders mixed parents and stops linked checks at a disabled child.
#[test]
fn standalone_tree_links_checks_and_respects_disabled_children() {
    use egui::accesskit::Toggled;
    use std::collections::BTreeSet;

    let children = [
        Branch {
            label: "Roadmap",
            children: &[],
        },
        Branch {
            label: "Report",
            children: &[],
        },
        Branch {
            label: "Protected",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Projects",
        children: &children,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, values| {
                paint_fixture_background(ui);
                tree_checkable(
                    ui,
                    egui::Id::unique("standalone-check-tree"),
                    &roots,
                    values,
                    TreeCheckConfig {
                        node_state: Some(&|path| {
                            if path == [0, 2] {
                                TreeNodeCheckState::CheckboxDisabled
                            } else {
                                TreeNodeCheckState::Enabled
                            }
                        }),
                        ..Default::default()
                    },
                );
            },
            BTreeSet::new(),
        );
    app.get_by_label("Expand Projects").click();
    app.run_steps(3);
    app.get_by_label("Check Roadmap").click();
    app.run_steps(3);
    assert_eq!(
        app.get_by_label("Check Projects")
            .accesskit_node()
            .toggled(),
        Some(Toggled::Mixed)
    );
    assert!(
        app.get_by_label("Check Protected")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut app, "tree", "40-checkable-mixed");
    app.get_by_label("Check Projects").click();
    app.run_steps(3);
    assert_eq!(app.state(), &BTreeSet::from([vec![0, 0], vec![0, 1]]));
    assert_eq!(
        app.get_by_label("Check Protected")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
}

/// Cascader multiple mode links enabled children, displays mixed parents and removes groups through tags.
#[test]
fn cascader_multiple_links_parent_and_leaf_checks() {
    use egui::accesskit::Toggled;
    use std::collections::BTreeSet;

    let children = [
        Branch {
            label: "Animals",
            children: &[],
        },
        Branch {
            label: "Cards",
            children: &[],
        },
        Branch {
            label: "Archived",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Toys",
        children: &children,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, values| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("multiple-cascader"),
                    "Categories",
                    &roots,
                    CascaderValue::Checked(values),
                    CascaderOptions {
                        node_enabled: Some(&|path| path != [0, 2]),
                        show_search: true,
                        ..Default::default()
                    },
                );
            },
            BTreeSet::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Categories")
        .click();
    app.run_steps(3);
    app.get_by_label("Toys").click();
    app.run_steps(3);
    app.get_by_label("Check Animals").click();
    app.run_steps(3);
    assert_eq!(
        app.get_by_label("Check Toys").accesskit_node().toggled(),
        Some(Toggled::Mixed)
    );
    assert!(
        app.get_by_label("Check Archived")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut app, "cascader", "60-multiple-mixed");
    app.get_by_label("Check Toys").click();
    app.run_steps(3);
    assert_eq!(app.state(), &BTreeSet::from([vec![0, 0], vec![0, 1]]));
    app.get_by_label("Remove Toys").click();
    app.run_steps(3);
    assert!(app.state().is_empty());
    app.get_by_label("Search Categories").focus();
    app.run_steps(3);
    app.get_by_label("Search Categories").type_text("Cards");
    app.run_steps(3);
    app.get_by_label("Check Toys / Cards");
    capture(&mut app, "cascader", "70-multiple-search");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(app.state(), &BTreeSet::from([vec![0, 1]]));
    app.get_by_label("Remove Cards");
    assert_eq!(
        app.get_by_label("Search Categories")
            .accesskit_node()
            .value()
            .as_deref(),
        Some(""),
    );
}

/// Drive standalone Tree drag events from a source row to an allowed destination.
#[test]
fn tree_drag_emits_scoped_drop_with_placement() {
    use std::cell::RefCell;

    let roots = [
        Branch {
            label: "Source",
            children: &[],
        },
        Branch {
            label: "Locked",
            children: &[],
        },
        Branch {
            label: "Destination",
            children: &[],
        },
    ];
    let result = RefCell::new(None);
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, selected| {
                paint_fixture_background(ui);
                tree_with(
                    ui,
                    egui::Id::unique("drag-tree"),
                    &roots,
                    selected,
                    None,
                    TreeOptions {
                        block_node: true,
                        allow_drop: Some(&|drop| drop.target != [1]),
                        on_drop: Some(&|drop| {
                            *result.borrow_mut() =
                                Some((drop.source.to_vec(), drop.target.to_vec(), drop.placement))
                        }),
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    let source_title = app.get_by_label("Source").rect();
    let source = pos2(source_title.left() - 36.0, source_title.center().y);
    let locked = app.get_by_label("Locked").rect().center();
    let destination = app.get_by_label("Destination").rect();
    let after = pos2(destination.center().x, destination.bottom() - 2.0);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    app.event(Event::PointerMoved(source));
    app.event(button(source, true));
    app.step();
    app.event(Event::PointerMoved(locked));
    app.run_steps(2);
    assert!(result.borrow().is_none());
    app.event(Event::PointerMoved(after));
    app.run_steps(2);
    capture(&mut app, "tree", "50-drag-insertion");
    app.event(button(after, false));
    app.run_steps(3);
    assert_eq!(
        *result.borrow(),
        Some((vec![0], vec![2], TreeDropPlacement::After))
    );
}

/// Expand the target ancestors and scroll to the nested node after the caller requests it.
#[test]
fn tree_scrolls_to_requested_nested_path() {
    use egui_antd::{Button, TreeScrollTo};

    let leaf_labels = (0..64)
        .map(|index| format!("Item {index}"))
        .collect::<Vec<_>>();
    let leaves = leaf_labels
        .iter()
        .map(|label| Branch {
            label,
            children: &[],
        })
        .collect::<Vec<_>>();
    let nested = [Branch {
        label: "Nested",
        children: &leaves,
    }];
    let branches = [Branch {
        label: "Root",
        children: &nested,
    }];
    let target = [0, 0, 43];
    let mut app = Harness::builder()
        .with_size([740.0, 350.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (path, expanded, request)| {
                paint_fixture_background(ui);
                if ui.add(Button::new("Scroll to Item 43")).clicked() {
                    expanded.extend([vec![0], vec![0, 0]]);
                    *request = true;
                }
                egui::ScrollArea::vertical()
                    .id_salt("tree scroll viewport")
                    .max_height(200.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().scroll.fade.strength = 0.0;
                        tree_with(
                            ui,
                            egui::Id::unique("tree scroll"),
                            &branches,
                            path,
                            Some(expanded),
                            TreeOptions {
                                scroll_to: request.then_some(TreeScrollTo {
                                    path: &target,
                                    align: Some(egui::Align::Min),
                                }),
                                ..Default::default()
                            },
                        );
                    });
            },
            (Vec::new(), std::collections::BTreeSet::new(), false),
        );
    app.run_steps(3);
    assert!(app.query_by_label("Item 43").is_none());
    let button = app.get_by_label("Scroll to Item 43").rect();
    app.get_by_label("Scroll to Item 43").click();
    app.run_steps(4);
    let row = app.get_by_role_and_label(Role::TreeItem, "Item 43").rect();
    assert!(row.top() >= button.bottom() && row.top() - button.bottom() <= 12.0);
    assert!(
        app.query_by_role_and_label(Role::TreeItem, "Item 0")
            .is_none()
    );
    assert!(app.state().0.is_empty());
    capture(&mut app, "tree", "82-programmatic-scroll");
    app.get_by_label("Item 43").click();
    app.run_steps(3);
    assert_eq!(app.state().0, target);
}

/// Each hierarchy requests a lazy path once and exposes the supplied children.
#[test]
fn hierarchy_loads_requested_children() {
    use std::cell::Cell;

    let child = [Branch {
        label: "Loaded child",
        children: &[],
    }];
    for component in ["tree", "cascader", "tree-select"] {
        let status = Cell::new(BranchLoadState::Unloaded);
        let requests = Cell::new(0);
        let mut app = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, (value, loaded)| {
                    paint_fixture_background(ui);
                    let roots = [Branch {
                        label: "Remote",
                        children: if *loaded { &child } else { &[] },
                    }];
                    let state = |_: &[usize]| status.get();
                    let request = |path: &[usize]| {
                        assert_eq!(path, &[0]);
                        requests.set(requests.get() + 1);
                        status.set(BranchLoadState::Loading);
                    };
                    let loading = Some(BranchLoading {
                        state: &state,
                        request: &request,
                    });
                    let id = egui::Id::unique("lazy-hierarchy");
                    if component == "tree" {
                        tree_with(
                            ui,
                            id,
                            &roots,
                            value,
                            None,
                            TreeOptions {
                                loading,
                                ..Default::default()
                            },
                        );
                    } else if component == "cascader" {
                        cascader_with(
                            ui,
                            id,
                            "Location",
                            &roots,
                            CascaderValue::Path(value),
                            CascaderOptions {
                                loading,
                                change_on_select: true,
                                ..Default::default()
                            },
                        );
                    } else {
                        tree_select_with(
                            ui,
                            id,
                            "Location",
                            &roots,
                            TreeSelectValue::One(value),
                            TreeSelectOptions {
                                loading,
                                ..Default::default()
                            },
                        );
                    }
                },
                (Vec::new(), false),
            );
        if component != "tree" {
            app.get_by_label("Location").click();
            app.run_steps(3);
        }
        if component == "cascader" {
            app.get_by_label("Remote").click();
        } else {
            app.get_by_label("Expand Remote").click();
        }
        app.run_steps(3);
        assert_eq!(requests.get(), 1);
        if component != "cascader" {
            app.get_by_label("Loading Remote");
        } else {
            assert_eq!(
                app.get_by_label("Remote")
                    .accesskit_node()
                    .description()
                    .as_deref(),
                Some("Loading children")
            );
        }
        let loading_name = if component == "tree-select" {
            "97-loading-children"
        } else {
            "80-loading-children"
        };
        capture(&mut app, component, loading_name);
        app.get_by_label("Remote").click();
        app.run_steps(3);
        assert_eq!(requests.get(), 1);
        if component == "cascader" {
            assert_eq!(app.state().0, [0]);
        } else {
            assert!(app.state().0.is_empty());
        }
        app.state_mut().1 = true;
        status.set(BranchLoadState::Ready);
        app.run_steps(3);
        let loaded_name = if component == "tree-select" {
            "98-loaded-children"
        } else {
            "81-loaded-children"
        };
        capture(&mut app, component, loaded_name);
        app.get_by_label("Loaded child").click();
        app.run_steps(3);
        assert_eq!(app.state().0, [0, 0]);
    }
}

/// Picker families resolve size and surface from the nearest provider unless explicitly set.
#[test]
fn selectors_inherit_scoped_size_and_variant() {
    use std::cell::Cell;
    use std::collections::BTreeSet;

    let empty = egui::Rect::NOTHING;
    let field_rects = Cell::new([[empty; 6]; 2]);
    let defaults = ComponentDefaults {
        size: Some(Size::Small),
        input_variant: Some(InputVariant::Filled),
        ..Default::default()
    };
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(|ui| {
            paint_fixture_background(ui);
            let mut rects = [[empty; 6]; 2];
            ConfigProvider::new(Theme::LIGHT).show_with(
                ui,
                ThemeMetrics::NORMAL,
                ComponentTokens::default(),
                defaults,
                |ui| {
                    for (index, rects) in rects.iter_mut().enumerate() {
                        let size = (index == 1).then_some(Size::Middle);
                        let variant = (index == 1).then_some(InputVariant::Outlined);
                        let presentation = SelectPresentation {
                            size,
                            variant,
                            ..Default::default()
                        };
                        let field = CompletionOptions {
                            size,
                            variant,
                            ..Default::default()
                        };
                        let id = egui::Id::unique(("picker-defaults", index));
                        rects[0] = select_with(
                            ui,
                            id.with("select"),
                            "Select value",
                            &[],
                            SelectMode::Single(&mut None),
                            SelectOptions {
                                presentation: presentation,
                                ..Default::default()
                            },
                        )
                        .rect;
                        rects[1] = tree_select_with(
                            ui,
                            id.with("tree"),
                            "Tree value",
                            &[],
                            TreeSelectValue::One(&mut Vec::new()),
                            TreeSelectOptions {
                                presentation,
                                ..Default::default()
                            },
                        )
                        .rect;
                        rects[2] = tree_select_checkable(
                            ui,
                            id.with("check-tree"),
                            "Tree checks",
                            &[],
                            &mut BTreeSet::new(),
                            TreeSelectCheckOptions {
                                size,
                                variant,
                                ..Default::default()
                            },
                        )
                        .rect;
                        rects[3] = cascader_with(
                            ui,
                            id.with("cascade"),
                            "Cascade value",
                            &[],
                            CascaderValue::Path(&mut Vec::new()),
                            CascaderOptions {
                                presentation,
                                ..Default::default()
                            },
                        )
                        .rect;
                        rects[4] =
                            auto_complete_with(ui, "Completion", &mut String::new(), &[], field)
                                .rect;
                        rects[5] = mentions_with(
                            ui,
                            "Mentions",
                            &mut String::new(),
                            &[],
                            MentionsOptions {
                                field,
                                ..Default::default()
                            },
                        )
                        .rect;
                    }
                },
            );
            field_rects.set(rects);
        });
    app.run_steps(3);
    let shot = capture(&mut app, "select", "85-provider-picker-defaults");
    for (index, rects) in field_rects.get().iter().enumerate() {
        let (size, fill) = if index == 0 {
            (Size::Small, Theme::LIGHT.disabled_fill)
        } else {
            (Size::Middle, Theme::LIGHT.surface)
        };
        for rect in rects {
            assert_eq!(rect.height(), ThemeMetrics::NORMAL.height(size));
            let point = rect.right_center() - egui::vec2(34.0, 0.0);
            assert_eq!(
                shot.get_pixel(point.x as u32, point.y as u32).0,
                fill.to_srgba_unmultiplied(),
            );
        }
    }
}

/// Exercise four surfaces and two validation colors on each selector family.
/// Example: a 300-point underlined TreeSelect still accepts a selected leaf.
#[test]
fn selectors_render_official_variants_and_statuses() {
    use std::cell::Cell;

    let roots = [Branch {
        label: "Example option",
        children: &[],
    }];
    let choices = [OptionItem {
        label: "Example option",
        enabled: true,
    }];
    let appearances = [
        ("Borderless", InputVariant::Borderless, InputStatus::Normal),
        ("Filled", InputVariant::Filled, InputStatus::Normal),
        ("Outlined", InputVariant::Outlined, InputStatus::Normal),
        ("Underlined", InputVariant::Underlined, InputStatus::Normal),
        ("Error", InputVariant::Outlined, InputStatus::Error),
        ("Warning", InputVariant::Outlined, InputStatus::Warning),
    ];
    for component in ["select", "cascader", "tree-select"] {
        let rects = Cell::new([egui::Rect::NOTHING; 6]);
        let mut app = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, (values, paths)| {
                    paint_fixture_background(ui);
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let mut current = [egui::Rect::NOTHING; 6];
                    for (index, (label, variant, status)) in appearances.into_iter().enumerate() {
                        let id = egui::Id::unique((component, label));
                        let presentation = SelectPresentation {
                            field_width: Some(300.0),
                            variant: Some(variant),
                            status,
                            ..Default::default()
                        };
                        current[index] = if component == "select" {
                            select_with(
                                ui,
                                id,
                                label,
                                &choices,
                                SelectMode::Single(&mut values[index]),
                                SelectOptions {
                                    presentation: presentation,
                                    placeholder: label,
                                    ..Default::default()
                                },
                            )
                        } else if component == "cascader" {
                            cascader_with(
                                ui,
                                id,
                                label,
                                &roots,
                                CascaderValue::Path(&mut paths[index]),
                                CascaderOptions {
                                    presentation,
                                    ..Default::default()
                                },
                            )
                        } else {
                            tree_select_with(
                                ui,
                                id,
                                label,
                                &roots,
                                TreeSelectValue::One(&mut paths[index]),
                                TreeSelectOptions {
                                    presentation,
                                    ..Default::default()
                                },
                            )
                        }
                        .rect;
                    }
                    rects.set(current);
                },
                ([None; 6], std::array::from_fn::<_, 6, _>(|_| Vec::new())),
            );
        app.run_steps(3);
        for rect in rects.get() {
            assert_eq!(rect.width(), 300.0, "{component}");
            assert_eq!(rect.height(), 32.0, "{component}");
        }
        let image = capture(&mut app, component, "126-variants-and-statuses");
        let border_colors = [Theme::LIGHT.error.normal, Theme::LIGHT.warning.normal];
        for (rect, color) in rects.get()[4..].iter().zip(border_colors) {
            let point = rect.center_top();
            assert!(
                (0..=1).any(|y| {
                    image.get_pixel(point.x as u32, point.y as u32 + y).0
                        == color.to_srgba_unmultiplied()
                }),
                "{component} at {point:?}"
            );
        }
        app.get_by_role_and_label(Role::ComboBox, "Underlined")
            .click();
        app.run_steps(3);
        app.get_by_label("Example option").click();
        app.run_steps(3);
        if component == "select" {
            assert_eq!(app.state().0[3], Some(0));
        } else {
            assert_eq!(app.state().1[3], [0]);
        }
    }
}

/// Keep custom affixes clear of the value and leave the clear button clickable.
/// Example: a SmileOutlined suffix becomes a clear affordance over a selected value.
#[test]
fn selectors_render_prefix_and_suffix_around_clearable_value() {
    let roots = [Branch {
        label: "Ada",
        children: &[],
    }];
    let choices = [OptionItem {
        label: "Ada",
        enabled: true,
    }];
    let icon = OfficialIcon::find("smile", IconStyle::Outlined).unwrap();
    let button_label = "User picker";
    for component in ["select", "cascader", "tree-select"] {
        let mut app = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, (value, path)| {
                    paint_fixture_background(ui);
                    let id = egui::Id::unique((component, button_label));
                    let presentation = SelectPresentation {
                        field_width: Some(240.0),
                        prefix: Some(egui_antd::SelectAffix::Text("User")),
                        suffix: Some(egui_antd::SelectAffix::Icon(icon)),
                        ..Default::default()
                    };
                    if component == "select" {
                        select_with(
                            ui,
                            id,
                            button_label,
                            &choices,
                            SelectMode::Single(value),
                            SelectOptions {
                                presentation: presentation,
                                allow_clear: true,
                                ..Default::default()
                            },
                        );
                    } else if component == "cascader" {
                        cascader_with(
                            ui,
                            id,
                            button_label,
                            &roots,
                            CascaderValue::Path(path),
                            CascaderOptions {
                                allow_clear: true,
                                presentation,
                                ..Default::default()
                            },
                        );
                    } else {
                        tree_select_with(
                            ui,
                            id,
                            button_label,
                            &roots,
                            TreeSelectValue::One(path),
                            TreeSelectOptions {
                                allow_clear: true,
                                presentation,
                                ..Default::default()
                            },
                        );
                    }
                },
                (Some(0), vec![0]),
            );
        capture(&mut app, component, "128-select-affixes");
        app.get_by_label(&format!("Clear {button_label}")).click();
        app.run_steps(3);
        if component == "select" {
            assert!(app.state().0.is_none());
        } else {
            assert!(app.state().1.is_empty());
        }
        app.get_by_role_and_label(Role::ComboBox, button_label)
            .click();
        app.run_steps(3);
        app.get_by_label("Ada").click();
        app.run_steps(3);
        assert_eq!(*app.state(), (Some(0), vec![0]));
    }
}

/// Verify linked and unlinked tag presentation on a checked Cascader branch.
/// Example: ShowChild displays two child tags while ShowParent keeps one tag.
#[test]
fn cascader_projects_checked_paths_using_both_strategies() {
    let leaves = [
        Branch {
            label: "Fish",
            children: &[],
        },
        Branch {
            label: "Cards",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Toys",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, values| {
                paint_fixture_background(ui);
                ui.spacing_mut().item_spacing.y = 8.0;
                for (label, checked_strategy) in [
                    ("Children", egui_antd::TreeCheckedStrategy::ShowChild),
                    ("Parent", egui_antd::TreeCheckedStrategy::ShowParent),
                ] {
                    cascader_with(
                        ui,
                        egui::Id::unique(label),
                        label,
                        &roots,
                        CascaderValue::Checked(values),
                        CascaderOptions {
                            checked_strategy,
                            presentation: SelectPresentation {
                                field_width: Some(320.0),
                                responsive_tags: true,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                }
            },
            std::collections::BTreeSet::from([vec![0, 0], vec![0, 1]]),
        );
    app.get_by_label("Remove Fish");
    app.get_by_label("Remove Cards");
    app.get_by_label("Remove Toys");
    capture(&mut app, "cascader", "130-checked-strategies");
    app.get_by_label("Remove Fish").click();
    app.run_steps(3);
    assert_eq!(app.state(), &std::collections::BTreeSet::from([vec![0, 1]]));
    assert!(app.query_by_label("Remove Toys").is_none());
}

/// Open TreeSelect with nested connectors and select a leaf after collapsing its parent.
/// Example: tree data starts expanded and clicking the squared switcher toggles the children.
#[test]
fn tree_select_renders_connectors_and_node_icons_in_open_popup() {
    let children = [
        Branch {
            label: "Release",
            children: &[],
        },
        Branch {
            label: "Archived",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Projects",
        children: &children,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, path| {
                paint_fixture_background(ui);
                tree_select_with(
                    ui,
                    egui::Id::unique("lines-and-icons"),
                    "Choose a project",
                    &roots,
                    TreeSelectValue::One(path),
                    TreeSelectOptions {
                        default_expand_all: true,
                        show_line: true,
                        node_icon: Some(&|_| OfficialIcon::find("carry-out", IconStyle::Outlined)),
                        presentation: SelectPresentation {
                            field_width: Some(300.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, "Choose a project")
        .click();
    app.run_steps(3);
    app.get_by_label("Release");
    capture(&mut app, "tree-select", "130-tree-lines-and-icons");
    app.get_by_label("Collapse Projects").click();
    app.run_steps(3);
    assert!(app.query_by_label("Release").is_none());
    app.get_by_label("Expand Projects").click();
    app.run_steps(3);
    app.get_by_label("Release").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 0]);
}

/// Select parent and child independently with no checkboxes. Example: clearing a child tag leaves the parent selected.
#[test]
fn tree_select_multiple_selects_parent_and_child_independently() {
    let leaves = [
        Branch {
            label: "My leaf",
            children: &[],
        },
        Branch {
            label: "Your leaf",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Parent",
        children: &leaves,
    }];
    let label = "Choose nodes";
    let search = "Search Choose nodes";
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, paths| {
                paint_fixture_background(ui);
                egui_antd::tree_select_with(
                    ui,
                    egui::Id::unique("plain-tree-multiple"),
                    label,
                    &roots,
                    egui_antd::TreeSelectValue::Multiple(paths),
                    TreeSelectOptions {
                        allow_clear: true,
                        show_search: true,
                        default_expand_all: true,
                        max_count: Some(2),
                        presentation: SelectPresentation {
                            field_width: Some(300.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_role_and_label(Role::ComboBox, label).click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::TreeItem, "Parent").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[vec![0]]);
    assert!(
        app.query_by_role_and_label(Role::CheckBox, "Check Parent")
            .is_none()
    );
    app.get_by_label(search).type_text("My");
    app.run_steps(3);
    assert!(app.query_by_label("Your leaf").is_none());
    app.get_by_role_and_label(Role::TreeItem, "My leaf").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[vec![0], vec![0, 0]]);
    assert!(app.get_by_label("Your leaf").accesskit_node().is_disabled());
    app.get_by_label("Remove Parent");
    app.get_by_label("Remove My leaf");
    capture(&mut app, "tree-select", "132-plain-multiple");
    app.get_by_label(search).focus();
    app.run_steps(2);
    app.key_press(Key::Backspace);
    app.run_steps(3);
    assert_eq!(app.state(), &[vec![0]]);
    assert!(!app.get_by_label("Your leaf").accesskit_node().is_disabled());
    app.get_by_label("Clear Choose nodes").click();
    app.run_steps(3);
    assert!(app.state().is_empty());
}

/// Enforce the tag count through linked checks and allow removals at capacity.
/// Example: an unchecked branch with two leaves needs two free tag slots.
#[test]
fn tree_select_limits_linked_checked_leaf_count() {
    use std::collections::BTreeSet;

    let first = [
        Branch {
            label: "Child 1-1",
            children: &[],
        },
        Branch {
            label: "Child 1-2",
            children: &[],
        },
    ];
    let second = [
        Branch {
            label: "Child 2-1",
            children: &[],
        },
        Branch {
            label: "Child 2-2",
            children: &[],
        },
    ];
    let roots = [
        Branch {
            label: "Parent 1",
            children: &first,
        },
        Branch {
            label: "Parent 2",
            children: &second,
        },
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, checked: &mut BTreeSet<Vec<usize>>| {
                paint_fixture_background(ui);
                let suffix = format!("{} / 3", checked.len());
                tree_select_checkable(
                    ui,
                    egui::Id::unique("checked-limit"),
                    "Checked leaves",
                    &roots,
                    checked,
                    TreeSelectCheckOptions {
                        max_count: Some(3),
                        field_width: Some(320.0),
                        suffix: Some(egui_antd::SelectAffix::Text(&suffix)),
                        ..Default::default()
                    },
                );
            },
            BTreeSet::from([vec![0, 0]]),
        );
    app.get_by_role_and_label(Role::ComboBox, "Checked leaves")
        .click();
    app.run_steps(3);
    app.get_by_label("Check Parent 1").click();
    app.run_steps(3);
    assert_eq!(app.state().len(), 2);
    assert!(
        app.get_by_label("Check Parent 2")
            .accesskit_node()
            .is_disabled()
    );
    app.get_by_label("Expand Parent 2").click();
    app.run_steps(3);
    app.get_by_label("Check Child 2-1").click();
    app.run_steps(3);
    assert_eq!(app.state().len(), 3);
    assert!(
        app.get_by_label("Check Child 2-2")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        !app.get_by_label("Check Child 2-1")
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(
        app.get_by_role_and_label(Role::ComboBox, "Checked leaves")
            .rect()
            .height(),
        32.0
    );
    capture(&mut app, "tree-select", "134-checkable-max-count");
    app.get_by_label("Check Child 2-1").click();
    app.run_steps(3);
    assert_eq!(app.state().len(), 2);
    assert!(
        !app.get_by_label("Check Child 2-2")
            .accesskit_node()
            .is_disabled()
    );
}

/// Select custom icons by expansion state and toggle leaf icons with the line setting.
/// Example: an expanded Projects node uses DownOutlined, then RightOutlined after collapse.
#[test]
fn tree_uses_configured_switcher_and_leaf_icons() {
    let leaves = [Branch {
        label: "Release",
        children: &[],
    }];
    let roots = [Branch {
        label: "Projects",
        children: &leaves,
    }];
    for component in ["tree", "tree-select"] {
        let switcher = |path: &[usize], expanded: bool| {
            assert_eq!(path, [0]);
            OfficialIcon::find(if expanded { "down" } else { "right" }, IconStyle::Outlined)
        };
        let mut app = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, (lines, path)| {
                    paint_fixture_background(ui);
                    let id = egui::Id::unique(component);
                    let leaf_icon = OfficialIcon::find("file", IconStyle::Outlined);
                    if component == "tree" {
                        tree_with(
                            ui,
                            id,
                            &roots,
                            path,
                            None,
                            TreeOptions {
                                default_expand_all: true,
                                show_line: *lines,
                                leaf_icon,
                                switcher_icon: Some(&switcher),
                                ..Default::default()
                            },
                        );
                    } else {
                        tree_select_with(
                            ui,
                            id,
                            "Projects picker",
                            &roots,
                            TreeSelectValue::One(path),
                            TreeSelectOptions {
                                default_expand_all: true,
                                show_line: *lines,
                                leaf_icon,
                                switcher_icon: Some(&switcher),
                                ..Default::default()
                            },
                        );
                    }
                },
                (true, Vec::new()),
            );
        if component == "tree-select" {
            app.get_by_role_and_label(Role::ComboBox, "Projects picker")
                .click();
            app.run_steps(3);
        }
        app.get_by_label("Release");
        capture(&mut app, component, "136-custom-switcher-and-leaf");
        app.get_by_label("Collapse Projects").click();
        app.run_steps(3);
        assert!(app.query_by_label("Release").is_none());
        app.get_by_label("Expand Projects").click();
        app.run_steps(3);
        app.state_mut().0 = false;
        app.run_steps(3);
        app.get_by_label("Release").click();
        app.run_steps(3);
        assert_eq!(app.state().1, [0, 0]);
    }
}

/// Wrap both Cascader menus around a caller footer. Example: filtering keeps the footer under results.
#[test]
fn cascader_keeps_custom_footer_after_columns_and_search_results() {
    let leaves = [Branch {
        label: "West Lake",
        children: &[],
    }];
    let roots = [Branch {
        label: "Zhejiang",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("custom-cascade-popup"),
                    "Region",
                    &roots,
                    CascaderValue::Path(value),
                    CascaderOptions {
                        show_search: true,
                        presentation: SelectPresentation {
                            popup_render: Some(&|ui, menu| {
                                menu(ui);
                                egui_antd::divider(ui, None);
                                egui::Frame::new().inner_margin(8).show(ui, |ui| {
                                    egui_antd::typography(
                                        ui,
                                        egui_antd::TextKind::Body,
                                        "The footer is not very short.",
                                    );
                                });
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    let footer = "The footer is not very short.";
    app.get_by_role_and_label(Role::ComboBox, "Region").click();
    app.run_steps(3);
    assert!(app.get_by_label(footer).rect().top() >= app.get_by_label("Zhejiang").rect().bottom());
    capture(&mut app, "cascader", "138-custom-dropdown-footer");
    app.get_by_label("Search Region").type_text("Lake");
    app.run_steps(3);
    let result = app.get_by_label("Zhejiang / West Lake");
    assert!(app.get_by_label(footer).rect().top() >= result.rect().bottom());
    result.click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 0]);
    assert!(app.query_by_label(footer).is_none());
}

/// Preserve a Select narrower than 80 points. Example: a 70-point field opens a 140-point popup.
#[test]
fn select_preserves_explicit_compact_width() {
    let choices = [OptionItem {
        label: "Demo",
        enabled: true,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("compact-width"),
                    "Compact",
                    &choices,
                    SelectMode::Single(value),
                    SelectOptions {
                        presentation: SelectPresentation {
                            size: Some(Size::Small),
                            field_width: Some(70.0),
                            popup_width: Some(140.0),
                            ..Default::default()
                        },
                        placeholder: "Pick",
                        ..Default::default()
                    },
                );
            },
            None,
        );
    let field = app.get_by_role_and_label(Role::ComboBox, "Compact");
    assert_eq!(field.rect().width(), 70.0);
    field.click();
    app.run_steps(3);
    let option = app.get_by_label("Demo");
    assert!(option.rect().width() > 120.0);
    capture(&mut app, "select", "140-compact-width");
    app.get_by_label("Demo").click();
    app.run_steps(3);
    assert_eq!(*app.state(), Some(0));
}

/// Stop selection at the configured limit. Example: removing one of three tags admits a new value.
#[test]
fn select_max_count_keeps_full_selection_removable() {
    let choices = [
        "Ava Swift",
        "Cole Reed",
        "Mia Blake",
        "Jake Stone",
        "Lily Lane",
    ]
    .map(|label| OptionItem {
        label,
        enabled: true,
    });
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, picked: &mut Vec<usize>| {
                paint_fixture_background(ui);
                let suffix = format!("{} / 3", picked.len());
                select_with(
                    ui,
                    egui::Id::unique("select-maximum"),
                    "Members",
                    &choices,
                    SelectMode::Multiple(picked),
                    SelectOptions {
                        presentation: SelectPresentation {
                            field_width: Some(360.0),
                            suffix: Some(egui_antd::SelectAffix::Text(&suffix)),
                            ..Default::default()
                        },
                        max_count: Some(3),
                        show_search: true,
                        ..Default::default()
                    },
                );
            },
            vec![0],
        );
    app.get_by_role_and_label(Role::ComboBox, "Members").click();
    app.run_steps(3);
    for label in ["Cole Reed", "Mia Blake"] {
        app.get_by_label(label).click();
        app.run_steps(3);
    }
    assert_eq!(app.state(), &[0, 1, 2]);
    assert!(
        app.get_by_label("Jake Stone")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut app, "select", "142-maximum-count");
    app.get_by_label("Remove Cole Reed").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 2]);
    assert!(
        !app.get_by_label("Jake Stone")
            .accesskit_node()
            .is_disabled()
    );
    app.get_by_label("Jake Stone").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 2, 3]);
}

/// Render and reopen the supplied initial value. Example: Zhejiang > Hangzhou > West Lake is already selected.
#[test]
fn cascader_opens_initial_path_with_mapped_options() {
    /// Data maintained by the caller. Example: `code` is stable while `name` is shown.
    struct Location<'a> {
        /// Stable value delivered after selection.
        code: &'a str,
        /// Display name used by the Cascader.
        name: &'a str,
    }
    let locations = [
        Location {
            code: "xihu",
            name: "West Lake",
        },
        Location {
            code: "xixi",
            name: "Xixi Wetland",
        },
    ];
    let leaves = locations.each_ref().map(|entry| Branch {
        label: entry.name,
        children: &[],
    });
    let cities = [Branch {
        label: "Hangzhou",
        children: &leaves,
    }];
    let roots = [Branch {
        label: "Zhejiang",
        children: &cities,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("initial-cascade-path"),
                    "Region",
                    &roots,
                    CascaderValue::Path(value),
                    CascaderOptions {
                        presentation: SelectPresentation {
                            field_width: Some(300.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            vec![0, 0, 0],
        );
    let trigger = app.get_by_role_and_label(Role::ComboBox, "Region");
    assert_eq!(
        trigger.accesskit_node().value().as_deref(),
        Some("Zhejiang / Hangzhou / West Lake")
    );
    trigger.click();
    app.run_steps(3);
    app.get_by_label("West Lake");
    capture(&mut app, "cascader", "142-initial-path");
    app.get_by_label("Xixi Wetland").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 0, 1]);
    assert_eq!(locations[app.state()[2]].code, "xixi");
}

/// Filter a Select by its label or a caller-provided alias. Example: b11 finds b22.
#[test]
fn select_searches_labels_and_mapped_fields() {
    let choices = ["a11", "b22", "c33", "d44"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    let fields = ["c11", "b11", "b33", "d44"];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, value| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("multi-field-search"),
                    "Options",
                    &choices,
                    SelectMode::Single(value),
                    SelectOptions {
                        presentation: SelectPresentation {
                            field_width: Some(220.0),
                            filter: Some(&|query, option| {
                                let query = query.to_ascii_lowercase();
                                option.label.contains(&query)
                                    || choices
                                        .iter()
                                        .position(|candidate| candidate.label == option.label)
                                        .is_some_and(|index| fields[index].contains(&query))
                            }),
                            ..Default::default()
                        },
                        show_search: true,
                        ..Default::default()
                    },
                );
            },
            None,
        );
    app.get_by_role_and_label(Role::ComboBox, "Options").click();
    app.run_steps(3);
    app.get_by_label("Search Options").type_text("B11");
    app.run_steps(3);
    app.get_by_label("b22");
    assert!(app.query_by_label("a11").is_none());
    assert!(app.query_by_label("c33").is_none());
    capture(&mut app, "select", "144-search-multiple-fields");
    app.key_press(Key::Enter);
    app.run_steps(3);
    assert_eq!(*app.state(), Some(1));
}

/// Anchor the popup to either horizontal edge above or below each kind of selector.
/// Example: TopEnd uses the field's top-right corner and opens upward.
#[test]
fn selectors_place_popups_at_four_field_corners() {
    let choices = [OptionItem {
        label: "West Lake",
        enabled: true,
    }];
    let branches = [Branch {
        label: "West Lake",
        children: &[],
    }];
    for component in ["select", "cascader", "tree-select"] {
        let mut app = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, (placement, value, path)| {
                    paint_fixture_background(ui);
                    ui.add_space(212.0);
                    ui.horizontal(|ui| {
                        ui.add_space(160.0);
                        let id = egui::Id::unique(component);
                        let presentation = SelectPresentation {
                            placement: *placement,
                            field_width: Some(200.0),
                            popup_width: Some(140.0),
                            ..Default::default()
                        };
                        if component == "select" {
                            select_with(
                                ui,
                                id,
                                "Location",
                                &choices,
                                SelectMode::Single(value),
                                SelectOptions {
                                    presentation: presentation,
                                    placeholder: "Location",
                                    ..Default::default()
                                },
                            );
                        } else if component == "cascader" {
                            cascader_with(
                                ui,
                                id,
                                "Location",
                                &branches,
                                CascaderValue::Path(path),
                                CascaderOptions {
                                    column_width: Some(140.0),
                                    presentation,
                                    ..Default::default()
                                },
                            );
                        } else {
                            tree_select_with(
                                ui,
                                id,
                                "Location",
                                &branches,
                                TreeSelectValue::One(path),
                                TreeSelectOptions {
                                    presentation,
                                    ..Default::default()
                                },
                            );
                        }
                    });
                },
                (egui::RectAlign::TOP_START, None, Vec::new()),
            );
        for (placement, top, right) in [
            (egui::RectAlign::TOP_START, true, false),
            (egui::RectAlign::TOP_END, true, true),
            (egui::RectAlign::BOTTOM_START, false, false),
            (egui::RectAlign::BOTTOM_END, false, true),
        ] {
            app.state_mut().0 = placement;
            app.run_steps(2);
            let control = app.get_by_role_and_label(Role::ComboBox, "Location");
            let field = control.rect();
            control.click();
            app.run_steps(3);
            let option = app.get_by_label("West Lake").rect();
            if top {
                assert!(option.bottom() < field.top(), "{component} {placement:?}");
            } else {
                assert!(option.top() > field.bottom(), "{component} {placement:?}");
            }
            if right {
                assert!(
                    (option.right() - field.right()).abs() <= 8.0,
                    "{component} {placement:?}"
                );
            } else {
                // TreeSelect reserves a 24-point disclosure slot even on a leaf.
                let inset = if component == "tree-select" {
                    28.0
                } else {
                    4.0
                };
                assert!(
                    (option.left() - field.left() - inset).abs() <= 4.0,
                    "{component} {placement:?} field={field:?}, option={option:?}"
                );
            }
            if top && right {
                capture(&mut app, component, "146-popup-placement");
            }
            app.get_by_label("West Lake").click();
            app.run_steps(3);
            if component == "select" {
                assert_eq!(app.state().1, Some(0));
            } else {
                assert_eq!(app.state().2, [0]);
            }
            app.state_mut().1 = None;
            app.state_mut().2.clear();
        }
    }
}

/// Search a Tree through controlled expansion and highlight matching text.
/// Example: "Lake" opens Hangzhou and keeps the nearby Park row visible.
#[test]
fn tree_search_highlights_matches_without_hiding_siblings() {
    use std::collections::BTreeSet;

    let leaves = [
        Branch {
            label: "West Lake",
            children: &[],
        },
        Branch {
            label: "City Park",
            children: &[],
        },
    ];
    let roots = [Branch {
        label: "Hangzhou",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (query, expanded, path): &mut (String, BTreeSet<Vec<usize>>, Vec<usize>)| {
                paint_fixture_background(ui);
                if ui
                    .add(
                        egui_antd::Input::new(query)
                            .placeholder("Search")
                            .width(232.0),
                    )
                    .changed()
                {
                    expanded.clear();
                    if !query.is_empty() && "West Lake".contains(query.as_str()) {
                        expanded.insert(vec![0]);
                    }
                }
                tree_with(
                    ui,
                    egui::Id::unique("searched-tree"),
                    &roots,
                    path,
                    Some(expanded),
                    TreeOptions {
                        search_query: Some(query.as_str()),
                        ..Default::default()
                    },
                );
            },
            (String::new(), BTreeSet::new(), Vec::new()),
        );
    assert!(app.query_by_label("West Lake").is_none());
    app.get_by_role(Role::TextInput).click();
    app.run_steps(3);
    app.get_by_role(Role::TextInput).type_text("Lake");
    app.run_steps(3);
    app.get_by_label("City Park");
    let row = app.get_by_label("West Lake").rect();
    let image = capture(&mut app, "tree", "148-search-highlights");
    let color_matches = |x, y| {
        let [r, g, b, _] = image.get_pixel(x, y).0;
        r > 170 && g < 100 && b < 100
    };
    assert!(
        (row.top() as u32..row.bottom() as u32)
            .any(|y| (row.left() as u32..row.right() as u32).any(|x| color_matches(x, y)))
    );
    app.get_by_label("West Lake").click();
    app.run_steps(3);
    assert_eq!(app.state().2, [0, 0]);
}

/// Open Cascader under a custom link and render the committed path next to it.
/// Example: selecting Hangzhou makes the text read Zhejiang, Hangzhou.
#[test]
fn cascader_opens_from_an_inline_link() {
    let leaves = [Branch {
        label: "Hangzhou",
        children: &[],
    }];
    let roots = [Branch {
        label: "Zhejiang",
        children: &leaves,
    }];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, path| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("link-cascader"),
                    "Change city",
                    &roots,
                    CascaderValue::Path(path),
                    CascaderOptions {
                        trigger: Some(&|ui, display| {
                            ui.horizontal(|ui| {
                                let current = if display.is_empty() {
                                    "Unselect".to_owned()
                                } else {
                                    display.replace(" / ", ", ")
                                };
                                egui_antd::typography(ui, egui_antd::TextKind::Body, &current);
                                ui.add(
                                    egui_antd::Button::new("Change city")
                                        .variant(egui_antd::ButtonVariant::Link)
                                        .size(Size::Small),
                                )
                            })
                            .inner
                        }),
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
    app.get_by_label("Unselect");
    app.get_by_label("Change city").click();
    app.run_steps(3);
    app.get_by_label("Zhejiang").click();
    app.run_steps(3);
    capture(&mut app, "cascader", "153-custom-trigger-link");
    app.get_by_label("Hangzhou").click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 0]);
    app.get_by_label("Zhejiang, Hangzhou");
    assert!(app.query_by_label("Hangzhou").is_none());
}

/// Accept the latest remote result and retain its identity in the selected tag.
/// Example: an old Ada reply arriving after Cole's reply cannot replace Cole.
#[test]
fn select_remote_keeps_latest_user_and_stable_value() {
    use egui_antd::{RemoteSelect, SelectRemoteOption, SelectValue};

    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (remote, selected)| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("remote-user-select"),
                    "Users",
                    &[],
                    SelectMode::Remote {
                        remote: remote,
                        selected: selected,
                    },
                    SelectOptions {
                        placeholder: "Select users",
                        ..Default::default()
                    },
                );
            },
            (RemoteSelect::default(), Vec::new()),
        );
    app.get_by_role_and_label(Role::ComboBox, "Users").click();
    app.run_steps(3);
    app.get_by_label("Search Users").type_text("A");
    app.run_steps(3);
    let first = app.state_mut().0.take_request().unwrap();
    assert_eq!(first.query, "A");
    app.key_press(Key::Backspace);
    app.run_steps(2);
    app.get_by_label("Search Users").type_text("Co");
    app.run_steps(3);
    let latest = app.state_mut().0.take_request().unwrap();
    assert_eq!(latest.query, "Co");
    let option = |value: &str, label: &str| SelectRemoteOption {
        value: SelectValue {
            value: value.to_owned(),
            label: label.to_owned(),
        },
        enabled: true,
    };
    assert!(
        app.state_mut()
            .0
            .resolve(latest.id, Ok(vec![option("u2", "Cole Reed")]))
    );
    assert!(
        !app.state_mut()
            .0
            .resolve(first.id, Ok(vec![option("u1", "Ada Swift")]))
    );
    app.run_steps(3);
    assert!(app.query_by_label("Ada Swift").is_none());
    app.get_by_label("Cole Reed");
    capture(&mut app, "select", "155-remote-user-search");
    app.get_by_label("Cole Reed").click();
    app.run_steps(3);
    assert_eq!(app.state().1, [option("u2", "Cole Reed").value]);
    app.get_by_label("Remove Cole Reed");
}

/// Compare all three Cascader trigger heights while each can still commit a value.
/// Example: the small trigger is 24 points high.
#[test]
fn cascader_uses_three_official_sizes() {
    let roots = [Branch {
        label: "Zhejiang",
        children: &[],
    }];
    let variants = [
        ("Large", Size::Large),
        ("Medium", Size::Middle),
        ("Small", Size::Small),
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, paths: &mut [Vec<usize>; 3]| {
                paint_fixture_background(ui);
                ui.spacing_mut().item_spacing.y = 8.0;
                for ((label, size), path) in variants.into_iter().zip(paths) {
                    cascader_with(
                        ui,
                        egui::Id::unique(label),
                        label,
                        &roots,
                        CascaderValue::Path(path),
                        CascaderOptions {
                            presentation: SelectPresentation {
                                size: Some(size),
                                field_width: Some(216.0),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                }
            },
            std::array::from_fn(|_| Vec::new()),
        );
    for (label, size) in variants {
        assert_eq!(
            app.get_by_role_and_label(Role::ComboBox, label)
                .rect()
                .height(),
            size.height()
        );
    }
    capture(&mut app, "cascader", "155-control-sizes");
    for (name, _) in variants {
        app.get_by_role_and_label(Role::ComboBox, name).click();
        app.run_steps(3);
        app.get_by_label("Zhejiang").click();
        app.run_steps(3);
    }
    assert_eq!(app.state(), &[vec![0], vec![0], vec![0]]);
}

/// Change a parent selection and replace the child options. Example: Jiangsu resets the city to Nanjing.
#[test]
fn selects_coordinate_province_and_city() {
    let to_options = |labels: [&'static str; 3]| {
        labels.map(|label| OptionItem {
            label,
            enabled: true,
        })
    };
    let provinces = ["Zhejiang", "Jiangsu"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    let cities = [
        to_options(["Hangzhou", "Ningbo", "Wenzhou"]),
        to_options(["Nanjing", "Suzhou", "Zhenjiang"]),
    ];
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, (province, city): &mut (Option<usize>, Option<usize>)| {
                paint_fixture_background(ui);
                ui.horizontal(|ui| {
                    let presentation = SelectPresentation {
                        field_width: Some(120.0),
                        ..Default::default()
                    };
                    if select_with(
                        ui,
                        egui::Id::unique("province-select"),
                        "Province",
                        &provinces,
                        SelectMode::Single(province),
                        SelectOptions {
                            presentation: presentation,
                            ..Default::default()
                        },
                    )
                    .changed()
                    {
                        *city = Some(0);
                    }
                    select_with(
                        ui,
                        egui::Id::unique("city-select"),
                        "City",
                        &cities[province.unwrap_or(0)],
                        SelectMode::Single(city),
                        SelectOptions {
                            presentation: presentation,
                            ..Default::default()
                        },
                    );
                });
            },
            (Some(0), Some(1)),
        );
    app.get_by_role_and_label(Role::ComboBox, "Province")
        .click();
    app.run_steps(3);
    app.get_by_role_and_label(Role::ListBoxOption, "Jiangsu")
        .click();
    app.run_steps(3);
    assert_eq!(*app.state(), (Some(1), Some(0)));
    app.get_by_role_and_label(Role::ComboBox, "City").click();
    app.run_steps(3);
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "Hangzhou")
            .is_none()
    );
    capture(&mut app, "select", "157-coordinate");
    app.get_by_role_and_label(Role::ListBoxOption, "Suzhou")
        .click();
    app.run_steps(3);
    assert_eq!(*app.state(), (Some(1), Some(1)));
}

/// Apply the caller's case-insensitive label filter. Example: UC matches Lucy.
#[test]
fn select_applies_custom_label_filter() {
    let options = ["Jack", "Lucy", "Tom"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, selected| {
                paint_fixture_background(ui);
                select_with(
                    ui,
                    egui::Id::unique("custom-label-filter"),
                    "People",
                    &options,
                    SelectMode::Single(selected),
                    SelectOptions {
                        presentation: SelectPresentation {
                            field_width: Some(160.0),
                            filter: Some(&|query, item| {
                                item.label.to_lowercase().contains(&query.to_lowercase())
                            }),
                            ..Default::default()
                        },
                        show_search: true,
                        placeholder: "Select a person",
                        ..Default::default()
                    },
                );
            },
            None,
        );
    app.get_by_role_and_label(Role::ComboBox, "People").click();
    app.run_steps(3);
    app.get_by_label("Search People").type_text("UC");
    app.run_steps(3);
    assert!(app.query_by_label("Jack").is_none());
    capture(&mut app, "select", "157-custom-filter-option");
    app.get_by_label("Lucy").click();
    app.run_steps(3);
    assert_eq!(*app.state(), Some(1));
}

/// Render an interactive area code in the field and identify options by their canonical path.
/// Example: 310000 opens the area action while West Lake still opens the Cascader.
#[test]
fn cascader_renders_selected_path_action_and_option_values() {
    let leaves = [Branch {
        label: "West Lake",
        children: &[],
    }];
    let roots = [Branch {
        label: "Zhejiang",
        children: &leaves,
    }];
    let actions = std::cell::Cell::new(0);
    let rendered = std::cell::Cell::new(false);
    let mut app = Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui_state(
            |ui, path| {
                paint_fixture_background(ui);
                cascader_with(
                    ui,
                    egui::Id::unique("cascader-render-value"),
                    "Choose path",
                    &roots,
                    CascaderValue::Path(path),
                    CascaderOptions {
                        display_render: Some(&|ui, path, label| {
                            ui.horizontal(|ui| {
                                let trigger =
                                    ui.add(egui_antd::Button::new(label).size(Size::Small));
                                if path == [0, 0]
                                    && ui
                                        .add(
                                            egui_antd::Button::new("310000")
                                                .variant(egui_antd::ButtonVariant::Link)
                                                .size(Size::Small),
                                        )
                                        .clicked()
                                {
                                    actions.set(actions.get() + 1);
                                }
                                trigger
                            })
                            .inner
                        }),
                        option_label: Some(&|path, name| {
                            if path == [0, 0] {
                                rendered.set(true);
                            }
                            let code = if path.len() == 1 { "zhejiang" } else { "xihu" };
                            format!("{name} ({code})")
                        }),
                        ..Default::default()
                    },
                );
            },
            vec![0, 0],
        );
    app.get_by_label("310000").click();
    app.run_steps(3);
    assert_eq!(actions.get(), 1);
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "West Lake")
            .is_none()
    );
    app.get_by_label("Choose path").click();
    app.run_steps(3);
    assert!(rendered.get());
    capture(&mut app, "cascader", "159-custom-selected-path");
    app.get_by_role_and_label(Role::ListBoxOption, "West Lake")
        .click();
    app.run_steps(3);
    assert_eq!(app.state(), &[0, 0]);
    assert!(
        app.query_by_role_and_label(Role::ListBoxOption, "West Lake")
            .is_none()
    );
}

/// Apply semantic style overrides while retaining selection. Example: the purple popup outline surrounds the option.
#[test]
fn selector_styles_apply_to_field_popup_and_options() {
    use egui::{Color32, CornerRadius, Stroke};

    let purple = Color32::from_rgb(114, 46, 209);
    let icon = OfficialIcon::find("meh", IconStyle::Outlined).unwrap();
    let branches = [Branch {
        label: "GuangZhou",
        children: &[],
    }];
    let options = [OptionItem {
        label: "GuangZhou",
        enabled: true,
    }];
    for component in ["select", "cascader", "tree-select", "tree"] {
        let mut app = Harness::builder()
            .with_size([740.0, 610.0])
            .with_theme(egui::Theme::Light)
            .with_context_setup(ui::configure_gallery_fonts)
            .build_ui_state(
                |ui, (index, path)| {
                    paint_fixture_background(ui);
                    let id = egui::Id::unique(("semantic-styles", component));
                    let presentation = SelectPresentation {
                        field_width: Some(300.0),
                        prefix: Some(egui_antd::SelectAffix::Icon(icon)),
                        variant: Some(InputVariant::Filled),
                        styles: egui_antd::SelectStyles {
                            field_radius: Some(CornerRadius::same(8)),
                            input_font_size: Some(16.0),
                            prefix_color: Some(purple),
                            suffix_color: Some(purple),
                            popup_border: Some(Stroke::new(1.0, purple)),
                            option_color: Some(purple),
                        },
                        ..Default::default()
                    };
                    match component {
                        "select" => {
                            select_with(
                                ui,
                                id,
                                "Function",
                                &options,
                                SelectMode::Single(index),
                                SelectOptions {
                                    presentation: presentation,
                                    placeholder: "Function",
                                    ..Default::default()
                                },
                            );
                        }
                        "cascader" => {
                            cascader_with(
                                ui,
                                id,
                                "Function",
                                &branches,
                                CascaderValue::Path(path),
                                CascaderOptions {
                                    presentation,
                                    ..Default::default()
                                },
                            );
                        }
                        "tree-select" => {
                            tree_select_with(
                                ui,
                                id,
                                "Function",
                                &branches,
                                TreeSelectValue::One(path),
                                TreeSelectOptions {
                                    presentation,
                                    ..Default::default()
                                },
                            );
                        }
                        _ => {
                            tree_with(
                                ui,
                                id,
                                &branches,
                                path,
                                None,
                                TreeOptions {
                                    frame: Some(
                                        egui::Frame::new()
                                            .inner_margin(8)
                                            .corner_radius(4)
                                            .stroke(Stroke::new(2.0, purple)),
                                    ),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                },
                (None, Vec::new()),
            );
        if component != "tree" {
            app.get_by_role_and_label(Role::ComboBox, "Function")
                .click();
            app.run_steps(3);
        }
        let image = capture(&mut app, component, "161-semantic-styles");
        assert!(
            image
                .pixels()
                .filter(|pixel| pixel.0 == [114, 46, 209, 255])
                .count()
                > 20,
            "{component}"
        );
        app.get_by_label("GuangZhou").click();
        app.run_steps(3);
        if component == "select" {
            assert_eq!(app.state().0, Some(0));
        } else {
            assert_eq!(app.state().1, [0]);
        }
    }
}

/// Set the fixture surface to the light Ant Design canvas used by gallery screenshots.
fn paint_fixture_background(ui: &mut egui::Ui) {
    let surface = ui.ctx().content_rect();
    ui.painter()
        .with_clip_rect(surface)
        .rect_filled(surface, 0, egui::Color32::WHITE);
}

/// Open a single component page. Example: `gallery("select")`.
fn gallery(slug: &str) -> Harness<'static, Gallery> {
    Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_eframe(|_| Gallery::for_component(slug))
}

/// Send a click to a visible control. Example: open the Team members combobox.
fn click(app: &mut Harness<'_, Gallery>, label: &str) {
    app.get_by_label(label).click();
    app.run_steps(3);
}

/// Send one complete key press. Example: ArrowDown advances one row.
fn press(app: &mut Harness<'_, Gallery>, key: Key) {
    app.key_press(key);
    app.run_steps(3);
}

/// Render the current native frame. Example: select/73-inline-multiple.png.
fn capture<S: 'static>(app: &mut Harness<'_, S>, slug: &str, name: &str) -> image::RgbaImage {
    let shot = app.render().expect("render picker");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let component = PathBuf::from(directory).join(slug);
        fs::create_dir_all(&component).expect("create component screenshot directory");
        shot.save(component.join(format!("{name}.png")))
            .expect("capture picker screenshot");
    }
    shot
}
