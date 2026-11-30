#![cfg(feature = "gallery")]

#[path = "../gallery/demos/content_styles_examples.rs"]
mod examples;

use egui::{Color32, Key, Pos2, Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use std::{env, fs, path::PathBuf};

/// Exercise pointer and arrow selection with independent styles. Example: Down moves from blue to orange.
#[test]
fn radio_styles_select_and_update() {
    let mut ui = fixture([620.0, 130.0], 0, examples::radio_styles);
    capture(&mut ui, "radio", "60-official-semantic-styles");
    ui.get_by_label("Object styles").click();
    ui.run_steps(4);
    ui.key_press(Key::ArrowDown);
    ui.run_steps(4);
    assert_eq!(*ui.state(), 1);
    assert!(ui.get_by_label("Function classNames").is_focused());
    capture(&mut ui, "radio", "62-official-semantic-styles-selected");
    ui.get_by_label("Object styles").click();
    ui.run_steps(4);
    assert_eq!(*ui.state(), 0);
}

/// Change one page in each styled control. Example: page 3 in the first row leaves the second on page 1.
#[test]
fn pagination_styles_preserve_independent_selection() {
    let mut ui = fixture(
        [620.0, 160.0],
        [egui_antd::PaginationState::default(); 2],
        examples::pagination_styles,
    );
    capture(&mut ui, "pagination", "60-official-semantic-styles");
    let buttons = |ui: &Harness<'_, [egui_antd::PaginationState; 2]>, label: &str| {
        let mut points: Vec<Pos2> = ui
            .query_all_by_label(label)
            .map(|node| node.rect().center())
            .collect();
        points.sort_by(|a, b| a.y.total_cmp(&b.y));
        points
    };
    let first = buttons(&ui, "3")[0];
    click_at(&mut ui, first);
    assert_eq!(ui.state().map(|state| state.current), [3, 1]);
    let second = buttons(&ui, "2")[1];
    click_at(&mut ui, second);
    assert_eq!(ui.state().map(|state| state.current), [3, 2]);
    ui.hover_at(egui::pos2(614.0, 150.0));
    ui.run_steps(4);
    capture(
        &mut ui,
        "pagination",
        "62-official-semantic-styles-selected",
    );
}

/// Follow the rendered article link. Example: the Principles row emits the official proximity URL.
#[test]
#[cfg(target_os = "macos")]
fn typography_article_shapes_bilingual_text_and_opens_links() {
    let mut ui = fixture([740.0, 1330.0], (), |ui, _| examples::typography_basic(ui));
    let principles = ui.get_by_role_and_label(Role::Link, "Principles").rect();
    assert!(principles.width() > 25.0);
    assert!(
        ui.get_by_role_and_label(Role::Heading, "介绍")
            .rect()
            .height()
            > 40.0
    );
    capture(&mut ui, "typography", "60-official-basic-article");
    ui.hover_at(principles.center());
    ui.step();
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: principles.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        ui.step();
    }
    assert!(ui.output().platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(url) if url.url == "https://ant.design/docs/spec/proximity")
    }));
}

/// Render the Typography table and exercise data row hover. Example: Enterprise highlights its row.
#[test]
fn typography_table_renders_all_plan_rows() {
    let mut ui = fixture([740.0, 310.0], (), |ui, _| examples::typography_table(ui));
    let title = ui
        .get_by_role_and_label(Role::Heading, "Typography with Table")
        .rect();
    assert!(title.height() >= 28.0);
    let enterprise = ui.get_by_label("Enterprise").rect();
    assert!(enterprise.top() > title.bottom());
    capture(&mut ui, "typography", "62-official-content-table");
    ui.hover_at(enterprise.center());
    ui.run_steps(4);
    capture(&mut ui, "typography", "64-official-content-table-hover");
}

/// Construct a white canvas with Ant's platform font. Example: a 620 point viewport fits both pagers.
fn fixture<S: 'static>(
    size: [f32; 2],
    state: S,
    mut render: impl FnMut(&mut egui::Ui, &mut S) + 'static,
) -> Harness<'static, S> {
    let mut ui = Harness::builder()
        .with_size(size)
        .with_theme(egui::Theme::Light)
        .with_pixels_per_point(1.0)
        .with_context_setup(egui_antd::gallery::configure_gallery_fonts)
        .with_render_cursor(false)
        .build_ui_state(
            move |ui, state| {
                ui.ctx()
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                render(ui, state);
            },
            state,
        );
    ui.run_steps(4);
    ui
}

/// Press and release the primary pointer at a point. Example: click the top row's page.
fn click_at<S>(ui: &mut Harness<'_, S>, point: Pos2) {
    ui.hover_at(point);
    ui.step();
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        ui.step();
    }
    ui.run_steps(4);
}

/// Save a real native raster frame under its component.
fn capture<S>(ui: &mut Harness<'_, S>, component: &str, name: &str) {
    let image = ui.render().expect("render native content");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join(component);
        fs::create_dir_all(&folder).expect("create component capture folder");
        image
            .save(folder.join(format!("{name}.png")))
            .expect("save native capture");
    }
}
