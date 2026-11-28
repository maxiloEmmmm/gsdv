#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{env, fs, path::PathBuf, sync::Arc};

use egui::{Event, ImeEvent, Key, Modifiers, OutputCommand, Role};
use egui_kittest::{Harness, kittest::Queryable};
use ui::Gallery;

const PASSAGE: &str = "The release includes dashboard improvements, faster review tools, and a new design system that keeps every workspace consistent.";

/// Activate Copy by keyboard and verify the exact clipboard command and icon feedback.
#[test]
fn copies_custom_text_and_reverts_feedback() {
    let mut app = gallery();
    app.get_by_role_and_label(Role::Button, "Copy").focus();
    app.run_steps(2);
    app.key_down(Key::Space);
    app.step();
    assert!(app.output().platform_output.commands.iter().any(|command| {
        matches!(command, OutputCommand::CopyText(text) if text == "deploy north-studio")
    }));
    app.key_up(Key::Space);
    app.run_steps(3);
    assert!(
        app.get_by_role_and_label(Role::Button, "Copied")
            .is_focused()
    );
    capture(&mut app, "20-copied");
    app.run_steps(200);
    assert!(app.get_by_role_and_label(Role::Button, "Copy").is_focused());
}

/// Cancel, save by keyboard, and commit a later edit on blur. Example: a trimmed title is saved.
#[test]
fn edits_text_in_place_with_ime_and_restores_focus() {
    let mut app = gallery();
    click(&mut app, Role::Button, "Edit");
    assert!(
        app.get_by_role_and_label(Role::MultilineTextInput, "Edit Edit the release title")
            .is_focused()
    );
    capture(&mut app, "30-editing");
    app.event(Event::Text(" discarded".to_owned()));
    press(&mut app, Key::Escape);
    app.get_by_value("Edit the release title");
    assert!(app.get_by_role_and_label(Role::Button, "Edit").is_focused());
    press(&mut app, Key::Enter);
    app.key_press_modifiers(Modifiers::COMMAND, Key::A);
    app.event(Event::Ime(ImeEvent::Preedit {
        text: "sho".to_owned(),
        active_range_chars: None,
    }));
    app.run_steps(2);
    app.key_press(Key::Enter);
    app.event(Event::Ime(ImeEvent::Commit("  Ship now  ".to_owned())));
    app.run_steps(3);
    assert!(
        app.get_by_role_and_label(Role::MultilineTextInput, "Edit Edit the release title")
            .is_focused()
    );
    press(&mut app, Key::Enter);
    app.get_by_value("Ship now");
    assert!(app.get_by_role_and_label(Role::Button, "Edit").is_focused());
    capture(&mut app, "40-edited");
    press(&mut app, Key::Enter);
    app.event(Event::Text(" today".to_owned()));
    app.run_steps(2);
    click(&mut app, Role::Link, "Expand");
    app.get_by_value("Ship now today");
}

/// Paste a two-line value, let the text determine the editor height, then cancel and save.
#[test]
fn adjusts_editor_height_when_pasted_text_wraps() {
    const PASTED: &str = "Release review goes live today\r\n across the team";
    const DISPLAY: &str = "Release review goes live today across the team";
    let mut app = gallery();
    click(&mut app, Role::Button, "Edit");
    let editor = "Edit Edit the release title";
    let single_row = app
        .get_by_role_and_label(Role::MultilineTextInput, editor)
        .rect();
    let paragraph = app.get_by_value(PASSAGE).rect();

    app.key_press_modifiers(Modifiers::COMMAND, Key::A);
    app.event(Event::Paste(PASTED.to_owned()));
    app.run_steps(3);
    let grown = app.get_by_role_and_label(Role::MultilineTextInput, editor);
    assert_eq!(grown.value().as_deref(), Some(DISPLAY));
    assert!(grown.rect().height() > single_row.height());
    assert!(app.get_by_value(PASSAGE).rect().top() > paragraph.top());
    capture(&mut app, "35-editing-wrapped");

    press(&mut app, Key::Escape);
    app.get_by_value("Edit the release title");
    assert!(app.get_by_role_and_label(Role::Button, "Edit").is_focused());
    press(&mut app, Key::Enter);
    let reset = app.get_by_role_and_label(Role::MultilineTextInput, editor);
    assert_eq!(reset.rect().height(), single_row.height());
    app.key_press_modifiers(Modifiers::COMMAND, Key::A);
    app.event(Event::Paste(PASTED.to_owned()));
    app.run_steps(3);
    assert!(
        app.get_by_role_and_label(Role::MultilineTextInput, editor)
            .rect()
            .height()
            > single_row.height()
    );
    app.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    app.run_steps(3);
    assert_eq!(
        app.get_by_role_and_label(Role::MultilineTextInput, editor)
            .value()
            .as_deref(),
        Some(DISPLAY)
    );
    press(&mut app, Key::Enter);
    app.get_by_value(DISPLAY);
    capture(&mut app, "45-edited-wrapped");
}

/// Keep Expand inline on the final clipped row and reveal the remaining text on activation.
#[test]
fn expands_and_collapses_with_the_link_on_the_last_row() {
    let mut app = gallery();
    let clipped = app.get_by_value(PASSAGE).rect();
    let expand = app.get_by_role_and_label(Role::Link, "Expand").rect();
    assert_eq!(clipped.height(), 44.0);
    assert_eq!(expand.bottom(), clipped.bottom());
    assert!(clipped.contains_rect(expand));
    capture(&mut app, "50-ellipsis");
    click(&mut app, Role::Link, "Expand");
    let full = app.get_by_value(PASSAGE).rect();
    let collapse = app.get_by_role_and_label(Role::Link, "Collapse").rect();
    assert!(full.height() > clipped.height() && full.contains_rect(collapse));
    capture(&mut app, "60-expanded");
    click(&mut app, Role::Link, "Collapse");
    // The collapsed paragraph may land under the previous button position.
    // Move outside so its hover Tooltip does not add a second copy of the value.
    app.hover_at(egui::pos2(720.0, 590.0));
    app.run_steps(12);
    assert_eq!(app.get_by_value(PASSAGE).rect().height(), clipped.height());
}

/// The shimmer changes glyph pixels without changing the text bounds or its accessible value.
#[test]
fn shimmer_animates_only_the_text() {
    let mut app = gallery();
    let text = app.get_by_value("Thinking...").rect();
    let first = app.render().expect("render first sweep position");
    app.run_steps(1);
    let after = app.render().expect("render later sweep position");
    assert_eq!(app.get_by_value("Thinking...").rect(), text);
    assert!((text.top() as u32..text.bottom() as u32).any(|y| {
        (text.left() as u32..text.right() as u32)
            .any(|x| first.get_pixel(x, y) != after.get_pixel(x, y))
    }));
    capture(&mut app, "70-shimmer");
}

/// Place the copy action before the paragraph, then activate it with a pointer.
#[test]
fn actions_can_precede_the_text() {
    use egui_antd::{
        TextKind, TypographyActionPlacement, TypographyCopy, TypographyOptions, typography_actions,
    };

    let mut app = Harness::builder().with_size([440.0, 260.0]).build_ui_state(
        |ui, text: &mut String| {
            typography_actions(
                ui,
                ui.make_persistent_id("start actions"),
                TextKind::Body,
                text,
                TypographyOptions {
                    action_placement: TypographyActionPlacement::Start,
                    copyable: Some(TypographyCopy::default()),
                    ..Default::default()
                },
            );
        },
        "Read the release notes".to_owned(),
    );
    app.run_steps(3);
    let paragraph = app.get_by_value("Read the release notes").rect();
    let copy = app.get_by_role_and_label(Role::Button, "Copy");
    assert_eq!(copy.rect().left(), paragraph.left());
    copy.click();
    app.step();
    assert!(app.output().platform_output.commands.iter().any(|command| {
        matches!(command, OutputCommand::CopyText(text) if text == "Read the release notes")
    }));
}

/// Render the native Typography gallery with its real font provider.
fn gallery() -> Harness<'static, Gallery> {
    Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            Gallery::for_component("typography")
        })
}

/// Click one labeled Typography control.
fn click(app: &mut Harness<'_, Gallery>, role: Role, label: &str) {
    app.get_by_role_and_label(role, label).click();
    app.run_steps(3);
}

/// Deliver a full keyboard action and let the next frame settle.
fn press(app: &mut Harness<'_, Gallery>, key: Key) {
    app.key_press(key);
    app.run_steps(3);
}

/// Save a real WGPU capture. Example: typography/20-copied.png.
fn capture<State>(app: &mut Harness<'_, State>, name: &str) {
    let shot = app.render().expect("render Typography");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let component = PathBuf::from(directory).join("typography");
        fs::create_dir_all(&component).expect("create Typography screenshot directory");
        shot.save(component.join(format!("{name}.png")))
            .expect("capture Typography screenshot");
    }
}

/// Render Ant's five title levels and expose their semantic heading levels.
#[test]
fn official_typography_headings() {
    use egui_antd::{HeadingLevel, TextKind, typography};
    use egui_kittest::kittest::NodeT;
    let mut app = official_harness().build_ui(|ui| {
        official_surface(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(9.45);
            for (level, label, gap) in [
                (HeadingLevel::One, "h1. Ant Design", 36.0),
                (HeadingLevel::Two, "h2. Ant Design", 28.8),
                (HeadingLevel::Three, "h3. Ant Design", 24.0),
                (HeadingLevel::Four, "h4. Ant Design", 19.2),
                (HeadingLevel::Five, "h5. Ant Design", 0.0),
            ] {
                typography(ui, TextKind::Heading(level), label);
                ui.add_space(gap);
            }
        });
    });
    app.run_steps(3);
    for (index, expected) in [46.0, 38.0, 32.0, 28.0, 24.0].into_iter().enumerate() {
        let label = format!("h{}. Ant Design", index + 1);
        let node = app.get_by_role_and_label(Role::Heading, &label);
        assert!((node.rect().height() - expected).abs() <= 0.05);
        assert_eq!(node.accesskit_node().level(), Some(index));
    }
    capture(&mut app, "official-heading-scale");
}

/// Verify status ink, highlight styling and external link activation in native output.
#[test]
fn official_typography_text_semantics() {
    use egui_antd::{TextKind, typography, typography_link};
    let mut app = official_harness().build_ui(|ui| {
        official_surface(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for (kind, label) in [
                (TextKind::Body, "default"),
                (TextKind::Secondary, "secondary"),
                (TextKind::Success, "success"),
                (TextKind::Warning, "warning"),
                (TextKind::Danger, "danger"),
                (TextKind::Disabled, "disabled"),
                (TextKind::Mark, "mark"),
                (TextKind::Code, "code"),
                (TextKind::Keyboard, "keyboard"),
                (TextKind::Underline, "underline"),
                (TextKind::Delete, "delete"),
                (TextKind::Strong, "strong"),
                (TextKind::Italic, "italic"),
            ] {
                typography(ui, kind, format!("Ant Design ({label})"));
            }
            typography_link(ui, "Ant Design (Link)", "https://ant.design", true);
        });
    });
    app.run_steps(3);
    let image = app.render().expect("render Typography styles");
    for (label, expected) in [
        ("success", [82, 196, 26, 255]),
        ("warning", [250, 173, 20, 255]),
        ("danger", [255, 77, 79, 255]),
        ("mark", [255, 229, 143, 255]),
    ] {
        let bounds = app.get_by_label(&format!("Ant Design ({label})")).rect();
        let colors = image::imageops::crop_imm(
            &image,
            bounds.left() as u32,
            bounds.top() as u32,
            bounds.width() as u32,
            bounds.height() as u32,
        )
        .to_image();
        assert!(
            colors.pixels().any(|pixel| pixel.0 == expected),
            "missing {label} ink"
        );
    }
    capture(&mut app, "official-text-semantics");
    app.get_by_role_and_label(Role::Link, "Ant Design (Link)")
        .click();
    app.step();
    assert!(
        app.output()
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command,
        OutputCommand::OpenUrl(url) if url.url == "https://ant.design" && url.new_tab))
    );
}

/// Exercise caller-owned expansion, row count and a preserved author suffix.
#[test]
fn official_typography_controlled_expansion_and_suffix() {
    use egui_antd::{
        SliderOptions, TextKind, TypographyCopy, TypographyEllipsis, TypographyExpand,
        TypographyOptions, slider_with, switch, typography_actions,
    };
    for controlled in [true, false] {
        let mut app = official_harness().build_ui_state(
            move |ui, (expanded, rows, accept): &mut (bool, f64, bool)| {
                official_surface(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(16.0, 0.0);
                    if controlled {
                        ui.add_space(5.0);
                    }
                    ui.horizontal(|ui| {
                        if controlled {
                            let toggle = switch(ui, "", expanded);
                            ui.ctx().accesskit_node_builder(toggle.id, |node| {
                                node.set_label("Reveal passage");
                            });
                        }
                        slider_with(
                            ui,
                            "Visible lines",
                            rows,
                            1.0..=if controlled { 20.0 } else { 10.0 },
                            SliderOptions {
                                length: Some(ui.available_width()),
                                ..Default::default()
                            },
                        );
                    });
                    ui.add_space(if controlled { 21.0 } else { 0.0 });
                    let mut text = if controlled {
                        OFFICIAL_PASSAGE.repeat(20)
                    } else {
                        OFFICIAL_ARTICLE.to_owned()
                    };
                    let result = typography_actions(
                        ui,
                        egui::Id::unique("typography official ellipsis"),
                        TextKind::Body,
                        &mut text,
                        TypographyOptions {
                            copyable: controlled.then(TypographyCopy::default),
                            ellipsis: Some(TypographyEllipsis {
                                rows: rows.round() as usize,
                                expanded: controlled.then_some(*expanded),
                                expandable: if controlled {
                                    TypographyExpand::Collapsible
                                } else {
                                    TypographyExpand::Expandable
                                },
                                suffix: if controlled {
                                    ""
                                } else {
                                    "--William Shakespeare"
                                },
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    );
                    if *accept && let Some(expanded_value) = result.expanded_changed {
                        *expanded = expanded_value;
                    }
                });
            },
            (false, if controlled { 2.0 } else { 1.0 }, !controlled),
        );
        app.run_steps(3);
        let expand = app.get_by_role_and_label(Role::Link, "Expand").rect();
        if !controlled {
            assert_eq!(
                rendered_passage(&app, "To be, or not to be")
                    .split_once("...")
                    .map(|(_, tail)| tail),
                Some("--William Shakespeare Expand"),
            );
        }
        capture(
            &mut app,
            if controlled {
                "official-controlled-collapsed"
            } else {
                "official-suffix"
            },
        );
        app.get_by_role_and_label(Role::Link, "Expand").click();
        app.run_steps(3);
        if controlled {
            assert!(!app.state().0);
            assert_eq!(
                app.get_by_role_and_label(Role::Link, "Expand").rect(),
                expand
            );
            let slider = app.get_by_role_and_label(Role::Slider, "Visible lines");
            slider.focus();
            app.run_steps(2);
            app.key_press(Key::ArrowRight);
            app.run_steps(3);
            assert_eq!(app.state().1, 3.0);
            assert!(app.get_by_role_and_label(Role::Link, "Expand").rect().top() > expand.top());
            app.key_press(Key::ArrowLeft);
            app.run_steps(3);
            app.get_by_role_and_label(Role::Switch, "Reveal passage")
                .click();
            app.run_steps(3);
            assert!(app.state().0);
            assert!(
                app.get_by_role_and_label(Role::Link, "Collapse")
                    .rect()
                    .top()
                    > expand.top()
            );
            app.remove_cursor();
            app.run_steps(15);
            capture(&mut app, "official-controlled-expanded");
            app.state_mut().2 = true;
            app.get_by_role_and_label(Role::Link, "Collapse").click();
            app.run_steps(3);
            assert!(!app.state().0);
            app.get_by_role_and_label(Role::Link, "Expand").click();
            app.run_steps(3);
            assert!(app.state().0);
        } else {
            assert_eq!(
                rendered_passage(&app, "To be, or not to be"),
                format!("{OFFICIAL_ARTICLE}--William Shakespeare"),
            );
            assert!(app.query_by_role_and_label(Role::Link, "Expand").is_none());
            capture(&mut app, "official-suffix-expanded");
        }
    }
}

/// Check that middle truncation keeps the final word in the text actually painted.
#[test]
fn official_typography_ellipsis_middle() {
    use egui_antd::{TextKind, TypographyEllipsis, TypographyOptions, typography_actions};
    let mut app = official_harness().build_ui(|ui| {
        official_surface(ui, |ui| {
            let mut prefix = concat!(
                "In the process of internal desktop applications development, many different ",
                "design specs and implementations would be involved, which might cause designers ",
                "and developers difficulties and duplication and reduce the efficiency of ",
            )
            .to_owned();
            let result = typography_actions(
                ui,
                egui::Id::unique("official middle ellipsis"),
                TextKind::Body,
                &mut prefix,
                TypographyOptions {
                    ellipsis: Some(TypographyEllipsis {
                        suffix: "development.",
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
            assert!(result.truncated);
        });
    });
    app.run_steps(3);
    let text = rendered_passage(&app, "In the process");
    assert!(text.ends_with("...development."), "{text}");
    assert!(!text.contains("reduce the efficiency"), "{text}");
    capture(&mut app, "official-ellipsis-middle");
}

/// Read the laid-out passage from the painter output, including truncation and its suffix.
fn rendered_passage<'a, State>(app: &'a Harness<'_, State>, prefix: &str) -> &'a str {
    app.output()
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with(prefix) => {
                Some(text.galley.job.text.as_str())
            }
            _ => None,
        })
        .expect("painted Typography passage")
}

const OFFICIAL_PASSAGE: &str =
    "Ant Design, a design language for background applications, is refined by Ant UED Team.";
const OFFICIAL_ARTICLE: &str = concat!(
    "To be, or not to be, that is the question: Whether it is nobler in the mind to suffer. ",
    "The slings and arrows of outrageous fortune Or to take arms against a sea of troubles, ",
    "And by opposing end them? To die: to sleep; No more; and by a sleep to say we end The ",
    "heart-ache and the thousand natural shocks That flesh is heir to, 'tis a consummation ",
    "Devoutly to be wish'd. To die, to sleep To sleep- perchance to dream: ay, there's the rub! ",
    "For in that sleep of death what dreams may come When we have shuffled off this mortal coil, ",
    "Must give us pause. There 's the respect That makes calamity of so long life",
);

/// Match the official page's white surface and 16-point inset.
fn official_surface(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let viewport = ui.ctx().content_rect();
    ui.ctx()
        .layer_painter(egui::LayerId::background())
        .rect_filled(viewport, 0, egui::Color32::WHITE);
    let rect = viewport.shrink(16.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_max_width(rect.width());
        contents(ui);
    });
}

/// Use the gallery font and a white test surface for the official samples.
fn official_harness<State>() -> egui_kittest::HarnessBuilder<State> {
    Harness::builder()
        .with_size([740.0, 480.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(|ctx| {
            ui::configure_gallery_fonts(ctx);
            ctx.all_styles_mut(|style| style.visuals.panel_fill = egui::Color32::WHITE);
        })
}
