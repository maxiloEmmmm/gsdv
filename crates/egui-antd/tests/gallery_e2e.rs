use egui_antd::gallery as ui;

use std::{env, fs, path::Path, sync::Arc};

use egui::{Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, Rect, pos2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;
use ui::Gallery;

/// Change a BorderBeam gradient and verify the card is decorated on its actual bounds.
#[test]
fn border_beam_gallery_decorates_existing_surfaces() {
    let mut gallery = harness_with_step(Gallery::for_component("border-beam"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 1660.0));
    gallery.set_render_cursor(false);
    gallery.run_steps(22);
    gallery.get_by_label("Workspace overview");
    gallery.get_by_label("Custom line width");
    gallery.get_by_label("Fast");
    gallery.get_by_label("Compact");
    let before = screenshot(&mut gallery, "border-beam/30-official-beam-ocean");
    let selector = gallery.get_by_label("Aurora");
    let area_top = selector.rect().bottom() as u32;
    selector.click();
    gallery.run_steps(22);
    let after = screenshot(&mut gallery, "border-beam/31-official-beam-aurora");
    let purple = |image: &RgbaImage| {
        (area_top..area_top + 175)
            .flat_map(|y| (20..510).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let [r, g, b, _] = image.get_pixel(x, y).0;
                b > r.saturating_add(55) && r > g.saturating_add(20)
            })
            .count()
    };
    assert_eq!(purple(&before), 0);
    assert!(purple(&after) > 5);
}

/// Check the gap pattern and tint of each horizontal Divider variant.
#[test]
fn divider_gallery_renders_official_rail_variants() {
    let mut divider = harness(Gallery::for_component("divider"), 1.0);
    divider.set_size(egui::vec2(740.0, 1460.0));
    divider.run_steps(4);
    let frame = screenshot(&mut divider, "divider/30-official-rail-patterns");
    let is_green = |pixel: &image::Rgba<u8>| {
        let [r, g, b, _] = pixel.0;
        g > r && g > b.saturating_add(45)
    };
    let mut rails = Vec::new();
    for label in ["Solid", "Dotted", "Dashed"] {
        let title = divider.get_by_label(label).rect();
        let top = (title.top() as u32).saturating_sub(1);
        let bottom = title.bottom() as u32 + 1;
        let hits = (top..=bottom)
            .map(|y| {
                (32..232)
                    .filter(|&x| is_green(frame.get_pixel(x, y)))
                    .count()
            })
            .max()
            .unwrap_or_default();
        rails.push(hits);
    }
    assert!(rails[0] > 180, "{rails:?}");
    assert!((20..150).contains(&rails[1]), "{rails:?}");
    assert!((40..180).contains(&rails[2]), "{rails:?}");
    let title_start = |label| {
        let bounds = divider.get_by_label(label).rect();
        let y = bounds.center().y as u32;
        // Scan near the title baseline. The pale rails are excluded by the dark-ink threshold.
        (24..716)
            .find(|&x| (y.saturating_sub(9)..=y + 9).any(|row| frame.get_pixel(x, row).0[0] < 160))
            .expect("painted title")
    };
    let left = title_start("classNames Function");
    let center = title_start("classNames Object");
    assert!(left + 150 < center);
}

/// Switch the official Flex examples from their initial layout. Example: large gaps measure 24 px.
#[test]
fn flex_gallery_controls_reflow_children() {
    let mut gallery = harness_with_step(Gallery::for_component("flex"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 1120.0));
    gallery.run_steps(3);
    let first = gallery.get_by_label("Flex tile 1").rect();
    let second = gallery.get_by_label("Flex tile 2").rect();
    assert_eq!(first.top(), second.top());
    assert_eq!(first.right(), second.left());
    gallery.get_by_label("vertical").click();
    gallery.run_steps(3);
    let first = gallery.get_by_label("Flex tile 1").rect();
    let second = gallery.get_by_label("Flex tile 2").rect();
    assert_eq!(first.left(), second.left());
    assert_eq!(first.bottom(), second.top());
    screenshot(&mut gallery, "flex/30-official-direction");

    let initial = gallery.get_by_label("Aligned primary 1").rect();
    gallery.get_by_label("space-between").click();
    gallery
        .get_by_role_and_label(egui::Role::Group, "Flex alignment")
        .get_by_label("flex-end")
        .click();
    gallery.run_steps(4);
    let first = gallery.get_by_label("Aligned primary 1").rect();
    let last = gallery.get_by_label("Aligned primary 4").rect();
    assert!((first.top() - initial.top() - 88.0).abs() < 1.0);
    assert!((last.right() - first.left() - 692.0).abs() < 1.0);
    screenshot(&mut gallery, "flex/31-official-alignment");

    let gap = |gallery: &Harness<'_, Gallery>| {
        gallery.get_by_label("Gap default").rect().left()
            - gallery.get_by_label("Gap primary").rect().right()
    };
    for (option, expected) in [("small", 8.0), ("medium", 16.0), ("large", 24.0)] {
        gallery
            .get_by_role_and_label(egui::Role::RadioGroup, "Flex gap")
            .get_by_label(option)
            .click();
        gallery.run_steps(3);
        assert!((gap(&gallery) - expected).abs() < 0.5);
    }
    gallery.get_by_label("customize").click();
    gallery.run_steps(3);
    let slider = gallery.get_by_label("Custom Flex gap").rect();
    let center = pos2(slider.left() + slider.width() * 0.4, slider.center().y);
    gallery.hover_at(center);
    gallery.step();
    pointer(&gallery, center, true);
    gallery.step();
    pointer(&gallery, center, false);
    gallery.run_steps(3);
    assert!((34.0..=46.0).contains(&gap(&gallery)));
    screenshot(&mut gallery, "flex/32-official-gap");

    gallery.set_size(egui::vec2(740.0, 1500.0));
    gallery.run_steps(3);
    let cover = gallery.get_by_label("Workspace landscape").rect();
    let button = gallery.get_by_label("Get Started").rect();
    assert!(cover.right() < button.left());
    assert!((cover.bottom() - button.bottom() - 32.0).abs() < 1.0);
    gallery.get_by_label("Get Started").click();
    gallery.step();
    assert!(gallery.output().platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(url) if url.url == "https://ant.design" && url.new_tab)
    }));
    screenshot(&mut gallery, "flex/33-official-combination");
}

/// Resize a controlled Splitter and reset the three-panel example with a pointer double-click.
#[test]
fn splitter_gallery_resets_controlled_sizes() {
    let mut gallery = harness_with_step(Gallery::for_component("splitter"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 1470.0));
    gallery.run_steps(3);
    let controlled = |gallery: &Harness<'_, Gallery>| {
        gallery
            .get_by_role_and_label(egui::Role::Group, "Controlled splitter")
            .get_by_role_and_label(egui::Role::Splitter, "Resize panels")
            .rect()
            .center()
    };
    let start = controlled(&gallery);
    drag_gallery_point(&mut gallery, start, start + egui::vec2(96.0, 0.0));
    let stretched = controlled(&gallery);
    assert!((stretched.x - start.x - 96.0).abs() < 1.0);
    gallery.get_by_label("Resize enabled").click();
    gallery.run_steps(3);
    drag_gallery_point(&mut gallery, stretched, stretched - egui::vec2(60.0, 0.0));
    assert_eq!(controlled(&gallery).x, stretched.x);
    screenshot(&mut gallery, "splitter/30-official-controlled");
    gallery
        .get_by_role_and_label(egui::Role::Group, "Controlled splitter")
        .get_by_label("Reset")
        .click();
    gallery.run_steps(3);
    assert!((controlled(&gallery).x - start.x).abs() < 1.0);

    let separator = |gallery: &Harness<'_, Gallery>| {
        gallery
            .get_by_role_and_label(egui::Role::Group, "Reset splitter")
            .get_by_label("Resize panels 1 and 2")
            .rect()
            .center()
    };
    let first = separator(&gallery);
    drag_gallery_point(&mut gallery, first, first + egui::vec2(70.0, 0.0));
    let moved = separator(&gallery);
    assert!((moved.x - first.x - 70.0).abs() < 1.0);
    let moved = moved + egui::vec2(0.0, 40.0);
    gallery.run_steps(20);
    gallery.hover_at(moved);
    gallery.step();
    for _ in 0..2 {
        pointer(&gallery, moved, true);
        gallery.step();
        pointer(&gallery, moved, false);
        gallery.step();
    }
    gallery.run_steps(3);
    let reset = separator(&gallery).x;
    assert!(
        (reset - first.x).abs() < 1.0,
        "{reset} remained after double click, expected {}",
        first.x
    );
    screenshot(&mut gallery, "splitter/31-official-double-reset");
}

/// Switch collapse icon visibility and independently resize an inner vertical Splitter.
#[test]
fn splitter_gallery_controls_icons_and_nested_layout() {
    let mut gallery = harness_with_step(Gallery::for_component("splitter"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 1970.0));
    gallery.run_steps(3);
    let icon_count = |gallery: &Harness<'_, Gallery>| {
        gallery
            .get_by_label("Collapsible icon splitter")
            .query_all_by_label_contains("Collapse panel")
            .count()
    };
    assert_eq!(icon_count(&gallery), 4);
    gallery.get_by_label("False").click();
    gallery.run_steps(3);
    assert_eq!(icon_count(&gallery), 0);
    screenshot(&mut gallery, "splitter/32-official-collapse-icons");
    gallery.get_by_label("Auto").click();
    gallery.run_steps(3);
    let group = gallery.get_by_label("Collapsible icon splitter");
    let middle = group.get_by_label("Resize panels 1 and 2").rect().center();
    gallery.hover_at(middle);
    gallery.run_steps(3);
    assert!(icon_count(&gallery) > 0);

    let top = gallery.get_by_label("Top").rect().center().y;
    let group = gallery.get_by_label("Nested splitter");
    let inner = group
        .query_all_by_label("Resize panels")
        .find(|bar| bar.rect().width() > bar.rect().height())
        .expect("inner separator")
        .rect()
        .center();
    drag_gallery_point(&mut gallery, inner, inner + egui::vec2(0.0, 45.0));
    assert!((gallery.get_by_label("Top").rect().center().y - top - 22.5).abs() < 1.0);
    screenshot(&mut gallery, "splitter/33-official-nested");
}

/// Check that the style examples paint a root fill and a dashed border around the pane.
#[test]
fn splitter_gallery_styles_root_and_dragger() {
    let mut gallery = harness(Gallery::for_component("splitter"), 1.0);
    gallery.set_size(egui::vec2(740.0, 2470.0));
    gallery.run_steps(3);
    let frame = screenshot(&mut gallery, "splitter/34-official-styled");
    let colored = gallery.get_by_label("Colored splitter").rect();
    let outlined = gallery.get_by_label("Outlined splitter").rect();
    assert_pixel(
        &frame,
        colored.left_top() + egui::vec2(12.0, 12.0),
        [255, 251, 230, 255],
    );
    let top = outlined.top() as u32 + 1;
    let count = (36..236)
        .filter(|&x| frame.get_pixel(x, top).0[0] < 150)
        .count();
    assert!(
        (50..165).contains(&count),
        "{count} dark pixels in the dashed border"
    );
}

/// Drag an existing hit target through one pointer motion. Example: a separator moves 96 points.
fn drag_gallery_point(gallery: &mut Harness<'_, Gallery>, start: Pos2, end: Pos2) {
    gallery.hover_at(start);
    gallery.step();
    pointer(gallery, start, true);
    gallery.step();
    gallery.event(Event::PointerMoved(end));
    gallery.step();
    pointer(gallery, end, false);
    gallery.run_steps(3);
}

/// Verify the Masonry demo follows viewport breakpoints. Example: 540 points places every item in one column.
#[test]
fn masonry_gallery_resizes_across_official_breakpoints() {
    let mut harness = harness(Gallery::for_component("masonry"), 1.0);
    for (width, columns, gap) in [
        (540.0, 1, 8.0),
        (740.0, 2, 12.0),
        (820.0, 3, 16.0),
        (1040.0, 4, 16.0),
    ] {
        harness.set_size(egui::vec2(width, 820.0));
        harness.run_steps(3);
        let first = harness.get_by_label("Masonry card 1").rect();
        let second = harness.get_by_label("Masonry card 2").rect();
        let last = harness
            .get_by_label(&format!("Masonry card {columns}"))
            .rect();
        let following = harness
            .get_by_label(&format!("Masonry card {}", columns + 1))
            .rect();
        let title = harness.get_by_label("Project 1").rect();
        assert_eq!(title.min - first.min, egui::vec2(13.0, 13.0));
        assert_eq!(first.height(), 120.0);
        assert_eq!(first.top(), last.top());
        if columns > 1 {
            assert!((second.left() - first.right() - gap).abs() < 0.1);
        }
        let previous = if columns == 1 { first } else { second };
        assert_eq!(previous.left(), following.left());
        assert!((following.top() - previous.bottom() - gap).abs() < 0.1);
        let image = screenshot(
            &mut harness,
            &format!("masonry/22-responsive-{columns}-columns"),
        );
        assert_pixel(
            &image,
            pos2(first.center().x, first.top() + 0.5),
            [240, 240, 240, 255],
        );
        assert_pixel(&image, first.center(), [255, 255, 255, 255]);
    }
}

/// Drive the gallery with egui events and verify the rendered pixels. Example: hovering Save turns it light blue.
#[test]
fn gallery_input_and_rendering() {
    let mut harness = gallery(1.0);

    let save = harness.get_by_label("Save changes").rect();
    let sample = pos2(save.left() + 7.0, save.center().y);
    assert_eq!(save.height(), 32.0);
    assert_eq!(harness.get_by_label("Small").rect().height(), 24.0);
    assert_eq!(harness.get_by_label("Large").rect().height(), 40.0);
    let resting = screenshot(&mut harness, "gallery/01-gallery");
    assert_pixel(&resting, sample, [22, 119, 255, 255]);
    for (label, color) in [
        ("Delete", [255, 77, 79, 255]),
        ("Preview", [245, 245, 245, 255]),
        ("Unavailable", [245, 245, 245, 255]),
    ] {
        let rect = harness.get_by_label(label).rect();
        assert_pixel(&resting, pos2(rect.left() + 7.0, rect.center().y), color);
    }

    harness.get_by_label("Save changes").hover();
    harness.step();
    assert_pixel(
        &screenshot(&mut harness, "button/02-button-hover"),
        sample,
        [64, 150, 255, 255],
    );

    pointer(&harness, save.center(), true);
    harness.step();
    assert_eq!(harness.state().activations, 0);
    assert_pixel(
        &screenshot(&mut harness, "button/03-button-pressed"),
        sample,
        [9, 88, 217, 255],
    );

    pointer(&harness, save.center(), false);
    harness.step();
    assert_eq!(harness.state().activations, 1);
    pointer(&harness, save.center(), true);
    harness.step();
    let outside = pos2(10.0, 10.0);
    harness.hover_at(outside);
    harness.step();
    pointer(&harness, outside, false);
    harness.step();
    assert_eq!(
        harness.state().activations,
        1,
        "release outside cancels the click"
    );

    harness.get_by_label("Saving").click();
    harness.step();
    harness.get_by_label("Unavailable").click();
    harness.step();
    assert_eq!(harness.state().activations, 1);

    harness.key_press(Key::Tab);
    harness.step();
    assert!(harness.get_by_label("Save changes").is_focused());
    let focus_sample = pos2(save.center().x, save.top() - 3.0);
    assert_pixel(
        &screenshot(&mut harness, "button/04-button-keyboard-focus"),
        focus_sample,
        [145, 202, 255, 255],
    );
    harness.key_press(Key::Enter);
    harness.step();
    harness.key_press(Key::Space);
    harness.step();
    assert_eq!(harness.state().activations, 3);

    let input = harness.get_by_label("Display name").rect();
    let email = harness.get_by_label("Email").rect();
    let warning = harness.get_by_label("Handle").rect();
    assert_eq!(input.height(), 32.0);
    assert_eq!(warning.height(), 24.0);
    assert_eq!(harness.get_by_label("Account ID").rect().height(), 40.0);
    assert_pixel(&resting, border(email), [255, 77, 79, 255]);
    assert_pixel(&resting, border(warning), [250, 173, 20, 255]);

    harness.get_by_label("Display name").hover();
    harness.step();
    assert_pixel(
        &screenshot(&mut harness, "input/05-input-hover"),
        border(input),
        [64, 150, 255, 255],
    );
    harness.get_by_label("Display name").click();
    harness.step();
    assert!(harness.get_by_label("Display name").is_focused());
    let focused = screenshot(&mut harness, "input/06-input-focus");
    assert_pixel(&focused, border(input), [22, 119, 255, 255]);
    assert_pixel(
        &focused,
        pos2(input.center().x, input.top() - 1.0),
        [230, 244, 255, 255],
    );

    harness.get_by_label("Display name").type_text("Alex");
    harness.step();
    assert_eq!(harness.state().name, "Alex");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.step();
    let selection = screenshot(&mut harness, "input/15-selection");
    assert!(
        (input.left() as u32 + 12..input.left() as u32 + 36).any(|x| {
            (input.top() as u32 + 9..input.bottom() as u32 - 9)
                .any(|y| selection.get_pixel(x, y).0 == [145, 202, 255, 255])
        }),
        "the Ant selection must be visible inside the text field"
    );
    harness.get_by_label("Display name").type_text("Taylor");
    harness.step();
    assert_eq!(harness.state().name, "Taylor");
    screenshot(&mut harness, "input/07-input-filled");

    harness.get_by_label("Clear display name").click();
    harness.run_steps(2);
    assert!(harness.state().name.is_empty());
    assert!(harness.get_by_label("Display name").is_focused());
    screenshot(&mut harness, "input/08-input-cleared");

    harness.event(Event::Ime(ImeEvent::Preedit {
        text: "nihao".into(),
        active_range_chars: None,
    }));
    harness.step();
    harness.event(Event::Ime(ImeEvent::Commit("你好".into())));
    harness.step();
    assert_eq!(harness.state().name, "你好");
    screenshot(&mut harness, "input/09-input-ime");
    harness.key_press(Key::Tab);
    harness.step();
    assert!(harness.get_by_label("Clear display name").is_focused());
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert!(harness.state().name.is_empty());
    assert!(harness.get_by_label("Display name").is_focused());

    harness.key_press(Key::Tab);
    harness.step();
    assert!(harness.get_by_label("Email").is_focused());
    let invalid = screenshot(&mut harness, "input/10-input-error-focus");
    assert_pixel(&invalid, border(email), [255, 77, 79, 255]);
    assert_pixel(
        &invalid,
        pos2(email.center().x, email.top() - 1.0),
        [255, 242, 240, 255],
    );

    harness.get_by_label("Account ID").click();
    harness.step();
    assert!(!harness.get_by_label("Account ID").is_focused());

    drop(harness);
    let mut harness = gallery(2.0);
    let save = harness.get_by_label("Save changes").rect();
    let hidpi = screenshot(&mut harness, "gallery/11-gallery-2x");
    assert_eq!(hidpi.dimensions(), (1480, 1220));
    assert_pixel(
        &hidpi,
        pos2((save.left() + 7.0) * 2.0, save.center().y * 2.0),
        [22, 119, 255, 255],
    );
}

/// Open the native gallery app in the rendering harness. Example: `gallery(2.0)` uses HiDPI.
fn gallery(scale: f32) -> Harness<'static, Gallery> {
    harness(Gallery::new(), scale)
}

/// Drive an eframe gallery with a configurable pixel scale. Example: `harness(app, 1.0)`.
fn harness(app: Gallery, scale: f32) -> Harness<'static, Gallery> {
    harness_with_step(app, scale, 1.0 / 4.0)
}

/// Drive the gallery at a fixed simulation clock. Example: 1/60 s captures feedback before it expires.
fn harness_with_step(app: Gallery, scale: f32, step: f32) -> Harness<'static, Gallery> {
    Harness::builder()
        .with_size([740.0, 610.0])
        .with_pixels_per_point(scale)
        .with_step_dt(step)
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            app
        })
}

/// Queue the start or end of a real pointer press. Example: `pointer(&harness, center, true)`.
fn pointer(harness: &Harness<'_, Gallery>, pos: Pos2, pressed: bool) {
    harness.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// Sample a straight edge away from rounded corners. Example: `border(input_rect)`.
fn border(rect: Rect) -> Pos2 {
    pos2(rect.center().x, rect.top() + 0.5)
}

/// Render the current frame and optionally write it to the capture directory. Example: `"01-gallery" → 01-gallery.png`.
fn screenshot(harness: &mut Harness<'_, Gallery>, name: &str) -> RgbaImage {
    let image = harness.render().expect("wgpu gallery render");
    publish_screenshot(&image, name);
    image
}

/// Save a complete frame or crop under the configured screenshot directory.
/// Example: `app/02-feedback` writes `app/02-feedback.png`.
fn publish_screenshot(image: &RgbaImage, name: &str) {
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = Path::new(&directory).join(format!("{name}.png"));
        fs::create_dir_all(path.parent().expect("screenshot parent")).expect("capture directory");
        let temporary = path.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save screenshot");
        fs::rename(temporary, path).expect("publish screenshot");
    }
}

/// Compare a rendered point with Ant Design's expected RGBA color.
fn assert_pixel(image: &RgbaImage, point: Pos2, expected: [u8; 4]) {
    let actual = image
        .get_pixel(point.x.floor() as u32, point.y.floor() as u32)
        .0;
    assert_eq!(actual, expected, "wrong rendered color at {point:?}");
}

/// Render each official component page independently. Example: Select produces `select/01-default.png`.
#[test]
fn catalog_rendering() {
    let mut failures = Vec::new();
    for component in ui::catalog::COMPONENTS {
        let result = std::panic::catch_unwind(|| {
            let mut harness = harness(Gallery::for_component(component.slug), 1.0);
            harness.run_steps(3);
            let frame = screenshot(&mut harness, &format!("{}/01-default", component.slug));
            assert_eq!(frame.dimensions(), (740, 610));
            let background = frame.get_pixel(1, 1);
            let drawn = frame
                .enumerate_pixels()
                .filter(|(_, y, color)| *y > 68 && color != &background)
                .count();
            assert!(
                drawn > 32,
                "{} rendered no content below its heading",
                component.title
            );
        });
        if result.is_err() {
            failures.push(component.slug);
        }
    }
    assert!(
        failures.is_empty(),
        "component renders failed for {failures:?}"
    );
}

/// Verify the scoped palette changes real button pixels and that App relays feedback.
#[test]
fn provider_and_app_interaction() {
    let mut config = harness(Gallery::for_component("config-provider"), 1.0);
    config.run_steps(2);
    let frame = screenshot(&mut config, "config-provider/02-scoped-theme");
    for (label, color) in [
        ("Default theme", [22, 119, 255, 255]),
        ("Local theme", [114, 46, 209, 255]),
    ] {
        let rect = config.get_by_label(label).rect();
        assert_pixel(&frame, pos2(rect.left() + 6.0, rect.center().y), color);
    }

    for (label, name, color, height) in [
        ("Dark", "03-dark", [22, 104, 220, 255], 32.0),
        ("Compact", "04-compact", [22, 119, 255, 255], 28.0),
        ("Dark compact", "05-dark-compact", [22, 104, 220, 255], 28.0),
        ("Light", "06-light-restored", [22, 119, 255, 255], 32.0),
    ] {
        config.get_by_label(label).click();
        config.run_steps(3);
        let button = config.get_by_label("Publish").rect();
        assert_eq!(button.height(), height);
        assert_eq!(config.get_by_label("Project name").rect().height(), height);
        assert_eq!(config.get_by_label("Default theme").rect().height(), 32.0);
        let image = screenshot(&mut config, &format!("config-provider/{name}"));
        assert_pixel(&image, pos2(button.left() + 6.0, button.center().y), color);
    }

    let mut app = harness(Gallery::for_component("app"), 1.0);
    app.get_by_label("Open message").click();
    app.run_steps(3);
    app.get_by_label("Success!");
    screenshot(&mut app, "app/02-feedback");
    assert!(app.query_by_label("Dismiss").is_none());
    app.hover_at(pos2(32.0, 170.0));
    app.run_steps(205);
    assert!(app.query_by_label("Success!").is_none());
}

/// Open each App feedback type and verify configured queue capacity and placement.
#[test]
fn app_feedback_uses_its_host_options() {
    let mut app = harness_with_step(Gallery::for_component("app"), 1.0, 1.0 / 60.0);
    app.get_by_label("Open modal").click();
    app.run_steps(18);
    assert!(
        app.query_by_label("This is a warning message").is_some()
            || app.query_by_value("This is a warning message").is_some()
    );
    screenshot(&mut app, "app/04-basic-modal");
    app.get_by_label("OK").click();
    app.run_steps(18);
    app.get_by_label("Open notification").click();
    app.run_steps(18);
    let top = app
        .query_by_label("Notification topLeft")
        .or_else(|| app.query_by_value("Notification topLeft"))
        .unwrap()
        .rect();
    assert!(top.left() < 180.0 && top.top() < 100.0);
    screenshot(&mut app, "app/05-basic-notification");
    let mut app = harness_with_step(Gallery::for_component("app"), 1.0, 1.0 / 60.0);
    app.run_steps(3);
    app.get_by_label("Message for only one").click();
    app.run_steps(18);
    let first = app.get_by_label("Success!").accesskit_node().id();
    app.get_by_label("Message for only one").click();
    app.run_steps(18);
    let replacement = app.get_by_label("Success!").accesskit_node().id();
    assert_ne!(first, replacement);
    app.get_by_label("Notification for bottomLeft").click();
    app.run_steps(18);
    let bottom = app
        .query_by_label("Notification")
        .or_else(|| app.query_by_value("Notification"))
        .unwrap()
        .rect();
    assert!(bottom.left() < 180.0 && bottom.top() > 360.0);
    screenshot(&mut app, "app/06-configured-feedback");
}

/// Compare provider-local size, language, direction, and a component palette override.
#[test]
fn config_provider_gallery_controls_change_scope() {
    let mut gallery = harness(Gallery::for_component("config-provider"), 1.0);
    gallery.set_size(egui::vec2(740.0, 880.0));
    gallery.run_steps(3);
    assert_eq!(
        gallery.get_by_label("Scoped size input").rect().height(),
        24.0
    );
    gallery.get_by_label("Large scope").click();
    gallery.run_steps(3);
    assert_eq!(
        gallery.get_by_label("Scoped size input").rect().height(),
        40.0
    );
    assert_eq!(
        gallery.get_by_label("Scoped size button").rect().height(),
        40.0
    );
    assert_eq!(gallery.get_by_label("Explicit size").rect().height(), 32.0);
    screenshot(&mut gallery, "config-provider/31-size-switch");
    gallery.get_by_label("中文作用域").click();
    gallery.run_steps(3);
    gallery.get_by_label("下一页");
    screenshot(&mut gallery, "config-provider/32-locale-switch");
    gallery.get_by_label("Right to left").click();
    gallery.run_steps(3);
    gallery.get_by_label("Scoped direction switch").click();
    gallery.run_steps(18);
    screenshot(&mut gallery, "config-provider/33-direction-switch");
    gallery.get_by_label("Radius 2").click();
    gallery.run_steps(3);
    let themed = gallery.get_by_label("Themed button").rect();
    let frame = screenshot(&mut gallery, "config-provider/34-theme-token-switch");
    assert_pixel(
        &frame,
        pos2(themed.left() + 7.0, themed.center().y),
        [0, 185, 107, 255],
    );
}

/// Change the reading direction and check the rendered checked switch thumb.
#[test]
fn config_provider_direction_matrix_mirrors_switch() {
    let mut gallery = harness_with_step(Gallery::for_component("config-provider"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 3150.0));
    gallery.set_render_cursor(false);
    gallery.run_steps(4);
    let y = (gallery.get_by_label("RTL").rect().top().floor() as u32).saturating_sub(16);
    let switch = gallery.get_by_label("Direction switch").rect();
    let before = gallery.render().expect("left-to-right switch");
    let pixel =
        |frame: &RgbaImage, x: f32| frame.get_pixel(x as u32, switch.center().y as u32).0[0];
    let before_left = pixel(&before, switch.left() + 10.0);
    let before_right = pixel(&before, switch.left() + 34.0);
    assert!(
        before_right > 220,
        "switch {switch:?}: {before_left} {before_right}"
    );
    gallery.get_by_label("RTL").click();
    gallery.run_steps(18);
    let after = gallery.render().expect("right-to-left switch");
    assert!(pixel(&after, switch.left() + 10.0) > 220);
    assert!(pixel(&after, switch.left() + 34.0) < 140);
    let crop = image::imageops::crop_imm(&after, 0, y, after.width(), 210).to_image();
    publish_screenshot(&crop, "config-provider/44-direction-matrix");
}

/// Change the locale used by the demo's temporal fields and modal actions.
#[test]
fn config_provider_locale_matrix_localizes_fields_and_modal() {
    let mut gallery = harness_with_step(Gallery::for_component("config-provider"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 2870.0));
    gallery.run_steps(4);
    let chinese = gallery.get_by_label("中文");
    let y = (chinese.rect().top().floor() as u32).saturating_sub(16);
    chinese.click();
    gallery.run_steps(5);
    for label in ["请选择日期", "请选择时间", "开始日期", "结束日期"] {
        gallery.get_by_label(label);
    }
    let frame = gallery.render().expect("wgpu locale matrix render");
    let matrix = image::imageops::crop_imm(&frame, 0, y, frame.width(), 250).to_image();
    publish_screenshot(&matrix, "config-provider/43-locale-matrix");
    gallery.get_by_label("Show Modal").click();
    gallery.run_steps(18);
    gallery.get_by_label("确定");
    gallery.get_by_label("取消").click();
    gallery.run_steps(18);
    gallery.get_by_label("English").click();
    gallery.run_steps(5);
    gallery.get_by_label("Show Modal").click();
    gallery.run_steps(18);
    gallery.get_by_label("OK");
}

/// Switch the full size matrix using the radio buttons. Example: a large Search field is 40 px.
#[test]
fn config_provider_size_matrix_inherits_and_preserves_state() {
    let mut gallery = harness_with_step(Gallery::for_component("config-provider"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 2110.0));
    gallery.set_render_cursor(false);
    gallery.run_steps(3);
    let mut previous_row_spacing = 0.0;
    for (label, height) in [("Small", 24.0), ("Medium", 32.0), ("Large", 40.0)] {
        let radio = gallery
            .get_by_role_and_label(egui::Role::RadioGroup, "Component size")
            .get_by_role_and_label(egui::Role::RadioButton, label);
        let y = (radio.rect().top().floor() as u32).saturating_sub(16);
        radio.click();
        gallery.run_steps(3);
        for field in [
            "Size matrix input",
            "Size matrix search",
            "Size matrix select",
            "Select date",
        ] {
            assert_eq!(
                gallery
                    .get_by_role_and_label(egui::Role::Group, "Size matrix")
                    .get_by_label(field)
                    .rect()
                    .height(),
                height,
                "{field} at {label}"
            );
        }
        for value in ["John Brown", "Jim Green", "Joe Black"] {
            gallery.get_by_label(value);
        }
        let first_row = gallery.get_by_label("John Brown").rect().center().y;
        let second_row = gallery.get_by_label("Jim Green").rect().center().y;
        assert!(second_row - first_row > previous_row_spacing);
        previous_row_spacing = second_row - first_row;
        if label == "Small" {
            gallery.get_by_label("Tab 2").click();
            gallery.get_by_label("Size matrix input").click();
            gallery.event(Event::Text("kept on resize".into()));
            gallery.run_steps(4);
        }
        gallery.get_by_label("Content of Tab Pane 2");
        assert_eq!(
            gallery
                .get_by_label("Size matrix input")
                .accesskit_node()
                .value()
                .as_deref(),
            Some("kept on resize")
        );
        let frame = gallery.render().expect("wgpu size matrix render");
        let matrix = image::imageops::crop_imm(&frame, 0, y, frame.width(), 1060).to_image();
        publish_screenshot(
            &matrix,
            &format!("config-provider/38-size-matrix-{}", label.to_lowercase()),
        );
    }
    let textarea = gallery.get_by_label("Size matrix text area").rect();
    // The editable text region reserves 24 points at the right for the clear affordance.
    let right = gallery.get_by_label("Size matrix input").rect().right();
    let start = pos2(right - 4.0, textarea.bottom() - 4.0);
    let end = start + egui::vec2(0.0, 32.0);
    gallery.hover_at(start);
    gallery.step();
    pointer(&gallery, start, true);
    gallery.step();
    gallery.event(Event::PointerMoved(end));
    gallery.run_steps(2);
    pointer(&gallery, end, false);
    gallery.run_steps(3);
    assert_eq!(
        gallery
            .get_by_label("Size matrix text area")
            .rect()
            .height(),
        textarea.height() + 32.0
    );
    let radio = gallery
        .get_by_role_and_label(egui::Role::RadioGroup, "Component size")
        .get_by_role_and_label(egui::Role::RadioButton, "Large");
    let y = (radio.rect().top().floor() as u32).saturating_sub(16);
    let frame = gallery.render().expect("wgpu resized matrix render");
    let matrix = image::imageops::crop_imm(&frame, 0, y, frame.width(), 1060).to_image();
    publish_screenshot(&matrix, "config-provider/39-size-matrix-resized");
}

/// Edit the radius and component color without recoloring the outer form actions.
#[test]
fn config_provider_theme_editor_applies_edited_tokens() {
    let mut gallery = harness_with_step(Gallery::for_component("config-provider"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 2560.0));
    gallery.set_render_cursor(false);
    gallery.run_steps(3);
    let preview = gallery.get_by_label("Theme editor button").rect();
    let preview_fill = preview.left_center() + egui::vec2(7.0, 0.0);
    let outer = gallery.get_by_label("Submit").rect();
    let outer_fill = outer.left_center() + egui::vec2(7.0, 0.0);
    let before = gallery.render().expect("wgpu theme preview");
    assert_pixel(&before, preview_fill, [0, 185, 107, 255]);
    gallery.get_by_label("Theme radius value").click();
    gallery.key_press_modifiers(Modifiers::COMMAND, Key::A);
    gallery.event(Event::Text("8".into()));
    gallery.key_press(Key::Enter);
    gallery.run_steps(4);
    assert_eq!(
        gallery
            .get_by_label("Theme radius value")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("8")
    );
    gallery.get_by_label("Button algorithm").click();
    gallery.get_by_label("Button Primary Color").click();
    gallery.run_steps(6);
    gallery.get_by_label("Hex color").click();
    gallery.key_press_modifiers(Modifiers::COMMAND, Key::A);
    gallery.event(Event::Text("aa22aa".into()));
    gallery.run_steps(6);
    gallery.get_by_label("Theme radius value").click();
    gallery.run_steps(6);
    let after = gallery.render().expect("wgpu edited theme preview");
    assert_pixel(&after, preview_fill, [170, 34, 170, 255]);
    assert_pixel(&after, outer_fill, [22, 119, 255, 255]);
    let y = (preview.top().floor() as u32).saturating_sub(16);
    let editor = image::imageops::crop_imm(&after, 0, y, after.width(), 430).to_image();
    publish_screenshot(&editor, "config-provider/40-theme-editor");
}

/// Check the holder's size, locale and color while its outer trigger remains middle-sized.
#[test]
fn config_provider_holder_applies_modal_context() {
    let mut gallery = harness_with_step(Gallery::for_component("config-provider"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 880.0));
    gallery.run_steps(3);
    assert_eq!(gallery.get_by_label("Modal").rect().height(), 32.0);
    gallery.get_by_label("Modal").click();
    gallery.run_steps(18);
    let okay = gallery.get_by_label("确定").rect();
    gallery.get_by_label("取消");
    let frame = screenshot(&mut gallery, "config-provider/35-holder-modal");
    assert_pixel(
        &frame,
        pos2(okay.left() + 6.0, okay.center().y),
        [114, 46, 209, 255],
    );
    gallery.get_by_label("取消").click();
    gallery.run_steps(18);
    assert!(gallery.query_by_label("确定").is_none());
    for (button, title, screenshot_name) in [
        ("message", "This is a normal message", "41-holder-message"),
        (
            "notification",
            "Notification Title",
            "42-holder-notification",
        ),
    ] {
        gallery.get_by_label(button).click();
        gallery.run_steps(15);
        let first = gallery.get_by_label(title).accesskit_node().id();
        gallery.get_by_label(button).click();
        gallery.run_steps(15);
        let current = gallery.get_by_label(title).accesskit_node().id();
        assert_ne!(first, current);
        screenshot(&mut gallery, &format!("config-provider/{screenshot_name}"));
    }
}

/// Compare a local off scope against the default expanding button wave.
#[test]
fn config_provider_scopes_button_motion() {
    let mut gallery = harness_with_step(Gallery::for_component("config-provider"), 1.0, 1.0 / 60.0);
    gallery.set_size(egui::vec2(740.0, 1020.0));
    gallery.run_steps(3);
    let disabled = gallery.get_by_label("Disabled").rect();
    let default = gallery.get_by_label("Default").rect();
    let baseline = screenshot(&mut gallery, "config-provider/36-wave-idle");
    for (button, rect, expected) in [("Disabled", disabled, false), ("Default", default, true)] {
        let at = pos2(rect.center().x, rect.top() - 4.0);
        gallery.get_by_label(button).click();
        gallery.step();
        gallery.run_steps(8);
        let frame = screenshot(&mut gallery, &format!("config-provider/36-wave-{button}"));
        let point = (at.x as u32, at.y as u32);
        assert_eq!(
            frame.get_pixel(point.0, point.1) != baseline.get_pixel(point.0, point.1),
            expected
        );
    }

    let inset = gallery.get_by_label("Inset").rect();
    let origin = pos2(inset.left() + 9.0, inset.center().y);
    let outside = pos2(origin.x, inset.top() - 4.0);
    let corner = inset.left_top();
    gallery.hover_at(origin);
    gallery.run_steps(20);
    let before = screenshot(&mut gallery, "config-provider/37-wave-inset-idle");
    pointer(&gallery, origin, true);
    gallery.step();
    pointer(&gallery, origin, false);
    gallery.step();
    gallery.run_steps(8);
    let expanded = screenshot(&mut gallery, "config-provider/37-wave-inset");
    let pixel =
        |image: &RgbaImage, at: Pos2| image.get_pixel(at.x.floor() as u32, at.y.floor() as u32).0;
    assert!(pixel(&expanded, origin)[0] > pixel(&before, origin)[0]);
    assert_eq!(
        pixel(&expanded, inset.right_center() - egui::vec2(5.0, 0.0)),
        pixel(&before, inset.right_center() - egui::vec2(5.0, 0.0))
    );
    assert_eq!(pixel(&expanded, outside), pixel(&before, outside));
    assert_eq!(pixel(&expanded, corner), pixel(&before, corner));
    gallery.run_steps(60);
    let settled = screenshot(&mut gallery, "config-provider/37-wave-inset-settled");
    assert_eq!(pixel(&settled, origin), pixel(&before, origin));
}

/// Exercise a filled validation field through hover and focus. Example: error hover uses colorErrorBgHover.
#[test]
fn filled_error_input_uses_the_semantic_hover_surface() {
    use egui_antd::{ConfigProvider, Input, InputStatus, InputVariant, Theme};

    let mut app = Harness::builder().with_size([260.0, 70.0]).build_ui_state(
        |ui, value: &mut String| {
            ConfigProvider::new(Theme::LIGHT).show(ui, |ui| {
                ui.add(
                    Input::new(value)
                        .width(220.0)
                        .variant(InputVariant::Filled)
                        .status(InputStatus::Error),
                )
                .accessible_name("Error input");
            });
        },
        String::from("Validation error"),
    );
    app.run_steps(2);
    let bounds = app.get_by_label("Error input").rect();
    let pixel = egui::pos2(bounds.right() - 15.0, bounds.center().y);
    assert_pixel(&app.render().unwrap(), pixel, [255, 242, 240, 255]);
    app.hover_at(bounds.center());
    app.run_steps(3);
    let hovered = app.render().expect("render hovered error field");
    assert_pixel(&hovered, pixel, [255, 241, 240, 255]);
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = Path::new(&root).join("config-provider");
        fs::create_dir_all(&folder).unwrap();
        hovered
            .save(folder.join("23-filled-error-hover.png"))
            .unwrap();
    }
    app.get_by_label("Error input").click();
    app.run_steps(2);
    assert_pixel(&app.render().unwrap(), pixel, [255, 255, 255, 255]);
}

/// Navigate the native gallery through its category tree and render the selected component.
#[test]
fn gallery_navigation() {
    let mut app = harness(Gallery::new().with_navigation(), 1.0);
    app.run_steps(2);
    app.get_by_label("Icon").click();
    app.run_steps(3);
    app.get_by_label("Search icons");
    screenshot(&mut app, "gallery/12-component-navigation");
}

/// Verify actual icon-button activation and the field examples from the official catalog.
#[test]
fn button_and_input_examples() {
    let mut buttons = harness(Gallery::for_component("button"), 1.0);
    buttons.run_steps(3);
    let circle = buttons.get_by_label("Search records").rect();
    assert_eq!(circle.width(), circle.height());
    assert_eq!(circle.height(), 32.0);
    assert!(buttons.get_by_label("Full-width action").rect().width() > 600.0);
    buttons.get_by_label("Search records").click();
    buttons.run_steps(3);
    buttons.get_by_label("Search actions: 1");
    screenshot(&mut buttons, "button/12-icon-ghost-and-block");

    let mut inputs = harness(Gallery::for_component("input"), 1.0);
    inputs.get_by_label("Variants and affixes").click();
    inputs.run_steps(3);
    let field = inputs.get_by_label("Short alias").rect();
    let image = screenshot(&mut inputs, "input/12-variants");
    assert_pixel(
        &image,
        pos2(field.left() + 10.0, field.bottom() - 5.0),
        [245, 245, 245, 255],
    );
    inputs.get_by_label("Short alias").click();
    inputs.step();
    inputs.event(Event::Text("abcde".into()));
    inputs.run_steps(2);
    inputs.get_by_label("4 / 4");

    inputs.get_by_label("Masked password").click();
    inputs.step();
    inputs.event(Event::Text("private-value".into()));
    inputs.run_steps(2);
    let masked = inputs.get_by_label("Masked password");
    assert_eq!(masked.value().as_deref(), Some("•••••••••••••"));
    inputs.get_by_label("Web address");
    inputs.get_by_label("Borderless text");
    screenshot(&mut inputs, "input/13-mask-and-limit");
}

/// Run the official currency parser and exact decimal stepping examples.
#[test]
fn numeric_formats_and_exact_steps() {
    let mut app = harness(Gallery::for_component("input-number"), 1.0);
    app.run_steps(3);
    let currency = app.get_by_label("Currency");
    let increment = app.get_by_label("Increase Currency").rect();
    assert_eq!(currency.rect().union(increment).width() + 1.0, 90.0);
    assert_eq!(currency.rect().height(), 32.0);
    assert_eq!(currency.value().as_deref(), Some("$ 1,000"));
    currency.click();
    app.run_steps(2);
    app.key_press_modifiers(Modifiers::COMMAND, Key::A);
    app.event(Event::Text("$ 1,250".into()));
    app.key_press(Key::Enter);
    app.run_steps(3);
    app.get_by_label("Currency value 1250");
    assert_eq!(
        app.get_by_label("Currency").value().as_deref(),
        Some("$ 1,250")
    );

    app.get_by_label("Increase Exact value").click();
    app.run_steps(3);
    app.get_by_label("Exact result 1.00000000000001");
    screenshot(&mut app, "input-number/30-formatter-and-exact-step");
    app.get_by_label("Clear exact value").click();
    app.run_steps(3);
    app.get_by_label("Exact result empty");
}

/// Verify component overrides paint independently within the same global scope.
#[test]
fn independent_component_tokens() {
    let mut app = harness(Gallery::for_component("config-provider"), 1.0);
    app.run_steps(2);
    let default = app.get_by_label("Publish").rect();
    let custom = app.get_by_label("Scoped submit").rect();
    app.get_by_label("Scoped input").click();
    app.run_steps(3);
    let input = app.get_by_label("Scoped input").rect();
    let image = screenshot(&mut app, "config-provider/07-component-tokens");
    assert_pixel(
        &image,
        pos2(default.left() + 6.0, default.center().y),
        [22, 119, 255, 255],
    );
    assert_pixel(
        &image,
        pos2(custom.left() + 6.0, custom.center().y),
        [0, 185, 107, 255],
    );
    assert_pixel(
        &image,
        pos2(input.left() + 0.5, input.center().y),
        [235, 47, 150, 255],
    );
}

/// Check that a nested override keeps the parent field's geometry and restores both scopes.
#[test]
fn nested_component_tokens_inherit_individual_properties() {
    use egui::Color32;
    use egui_antd::{
        Button, ButtonTokens, ComponentTokens, ConfigProvider, PrimaryToken, Theme, ThemeMetrics,
    };
    let inherited = ComponentTokens {
        button: Some(ButtonTokens {
            padding_inline: Some(35.0),
            primary: Some(PrimaryToken::Color(Color32::from_rgb(22, 119, 255))),
            ..Default::default()
        }),
        ..Default::default()
    };
    let local = ComponentTokens {
        button: Some(ButtonTokens {
            primary: Some(PrimaryToken::Color(Color32::from_rgb(114, 46, 209))),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut app = Harness::builder().with_size([400.0, 180.0]).build_ui(|ui| {
        ConfigProvider::new(Theme::LIGHT).show_with(
            ui,
            ThemeMetrics::NORMAL,
            inherited,
            egui_antd::ComponentDefaults::default(),
            |ui| {
                ui.add(Button::primary("Publish"))
                    .accessible_name("Parent button");
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    local,
                    egui_antd::ComponentDefaults::default(),
                    |ui| {
                        ui.add(Button::primary("Publish"))
                            .accessible_name("Child button");
                    },
                );
                ui.add(Button::primary("Publish"))
                    .accessible_name("Restored parent");
            },
        );
        ui.add(Button::primary("Publish"))
            .accessible_name("Default button");
    });
    let outer = app.get_by_label("Parent button").rect();
    let inner = app.get_by_label("Child button").rect();
    let restored = app.get_by_label("Restored parent").rect();
    let default = app.get_by_label("Default button").rect();
    assert_eq!(outer.width(), inner.width());
    assert_eq!(outer.width(), restored.width());
    assert!(outer.width() > default.width() + 20.0);
    let paint = app.render().expect("render nested configurations");
    assert_pixel(
        &paint,
        pos2(inner.left() + 6.0, inner.center().y),
        [114, 46, 209, 255],
    );
    assert_pixel(
        &paint,
        pos2(restored.left() + 6.0, restored.center().y),
        [22, 119, 255, 255],
    );
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = Path::new(&root).join("config-provider");
        fs::create_dir_all(&folder).expect("create capture directory");
        paint
            .save(folder.join("08-nested-tokens.png"))
            .expect("capture nested configurations");
    }
}

/// Exercise multiline editing, search submission, password reveal and the OTP formatter.
#[test]
fn specialized_editor_examples() {
    let mut app = harness(Gallery::for_component("input"), 1.0);
    app.get_by_label("TextArea, Search, Password and OTP")
        .click();
    app.run_steps(3);
    let notes = app.get_by_label("Project notes");
    assert_eq!(notes.rect().height(), 76.0);
    notes.click();
    app.run_steps(2);
    app.event(Event::Text("First line".into()));
    app.key_press(Key::Enter);
    app.event(Event::Text("Second line".into()));
    app.run_steps(3);
    app.get_by_label("Project query").click();
    app.run_steps(2);
    app.event(Event::Text("Ant Design".into()));
    app.key_press(Key::Enter);
    app.run_steps(3);
    app.get_by_label("Search submissions 1");
    app.get_by_label("Project password").click();
    app.run_steps(2);
    app.event(Event::Text("secret".into()));
    app.run_steps(2);
    assert_eq!(
        app.get_by_label("Project password").value().as_deref(),
        Some("••••••")
    );
    app.get_by_label("Show password").click();
    app.run_steps(3);
    assert_eq!(
        app.get_by_label("Project password").value().as_deref(),
        Some("secret")
    );
    app.get_by_label("Project code").click();
    app.run_steps(2);
    app.event(Event::Paste("ab1234".into()));
    app.run_steps(3);
    app.get_by_label("Code AB1234");
    screenshot(&mut app, "input/20-specialized-editors");
    let code = app.get_by_label("Project code").rect();
    let second_cell = pos2(code.left() + 56.0, code.center().y);
    app.hover_at(second_cell);
    app.step();
    pointer(&app, second_cell, true);
    app.step();
    pointer(&app, second_cell, false);
    app.step();
    app.event(Event::Text("z".into()));
    app.run_steps(3);
    app.get_by_label("Code AZ1234");
    screenshot(&mut app, "input/21-otp-replace-cell");
}

/// Check geometry and paint sampled from Ant Design 6.7.2's browser controls.
#[test]
fn browser_control_geometry_matches_native() {
    use egui_antd::{Button, Input, segmented, slider, switch};
    let mut pin = true;
    let mut volume = 30.0;
    let mut section = 0;
    let mut text = String::new();
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_context_setup(ui::configure_gallery_fonts)
        .build_ui(|ui| {
            ui.painter()
                .rect_filled(ui.max_rect(), 0, egui::Color32::WHITE);
            ui.horizontal(|ui| {
                ui.add(Button::primary("Primary"));
                ui.add(Input::new(&mut text).width(160.0).placeholder("Outlined"))
                    .accessible_name("Outlined input");
                switch(ui, "Runtime switch", &mut pin);
            });
            segmented(ui, &["Daily", "Weekly", "Monthly"], &mut section);
            slider(ui, "Volume", &mut volume, 0.0..=100.0);
        });
    harness.run_steps(2);
    let primary = harness.get_by_label("Primary").rect();
    let input = harness.get_by_label("Outlined input").rect();
    let switch = harness.get_by_label("Runtime switch").rect();
    let segment = harness.get_by_label("Daily").rect();
    let slider = harness
        .get_by_role_and_label(egui::Role::Slider, "Volume")
        .rect();

    assert_eq!(primary.height(), 32.0);
    assert_eq!(input.size(), egui::vec2(160.0, 32.0));
    assert_eq!(switch.height(), 22.0);
    assert_eq!(segment.height(), 28.0);
    let paint = harness.render().expect("render Ant geometry samples");
    assert_pixel(
        &paint,
        pos2(primary.left() + 7.0, primary.center().y),
        [22, 119, 255, 255],
    );
    assert_pixel(
        &paint,
        pos2(input.left() + 0.5, input.center().y),
        [217, 217, 217, 255],
    );
    let has_hint = (input.left() as u32 + 12..input.left() as u32 + 100).any(|x| {
        (input.top() as u32 + 5..input.bottom() as u32 - 5).any(|y| {
            let color = paint.get_pixel(x, y).0;
            color[0] < 245 && color[0] == color[1] && color[1] == color[2]
        })
    });
    assert!(has_hint, "outlined input placeholder must be painted");
    assert_pixel(
        &paint,
        pos2(switch.left() + 10.0, switch.center().y),
        [22, 119, 255, 255],
    );
    assert_pixel(
        &paint,
        pos2(slider.left() + 14.0, slider.center().y),
        [145, 202, 255, 255],
    );
    assert_pixel(
        &paint,
        pos2(slider.right() - 17.0, slider.center().y),
        [245, 245, 245, 255],
    );
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = Path::new(&directory).join("reference");
        fs::create_dir_all(&folder).expect("reference capture directory");
        paint
            .save(folder.join("native-control-geometry.png"))
            .expect("save control geometry");
    }
}
