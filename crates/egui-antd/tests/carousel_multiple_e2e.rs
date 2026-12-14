use std::{env, fs, path::PathBuf, time::Duration};

use egui::{Align2, Color32, FontId, Key, Response, Ui, pos2, vec2};
use egui_antd::{
    CarouselArrow, CarouselArrowState, CarouselBreakpoint, CarouselCommand, CarouselDotPlacement,
    CarouselOptions, CarouselTokens, ComponentDefaults, ComponentTokens, ConfigProvider, Theme,
    ThemeMetrics, carousel_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

const COLORS: [Color32; 6] = [
    Color32::from_rgb(54, 77, 121),
    Color32::from_rgb(70, 94, 141),
    Color32::from_rgb(88, 109, 157),
    Color32::from_rgb(41, 67, 103),
    Color32::from_rgb(58, 94, 133),
    Color32::from_rgb(82, 116, 147),
];

const BREAKPOINTS: &[CarouselBreakpoint] = &[CarouselBreakpoint {
    max_width: 430.0,
    slides_to_show: 2,
    slides_to_scroll: 1,
}];

/// Rendered carousel controls and reported transitions for the browser scenario.
#[derive(Default)]
struct State {
    /// Current leading slide.
    page: usize,
    /// Allow the visible window to wrap.
    infinite: bool,
    /// Draw from top to bottom when true.
    vertical: bool,
    /// Use component-token overrides in this render.
    custom_tokens: bool,
    /// Host command consumed on the next render.
    command: Option<CarouselCommand>,
    /// Slides passed to the visible drawing callback on the last frame.
    drawn: Vec<usize>,
    /// Most recently completed target.
    settled: Option<usize>,
}

/// Build the reference six-color carousel in the native render harness.
fn carousel_test(state: State) -> Harness<'static, State> {
    Harness::builder()
        .with_size([600.0, 210.0])
        .with_step_dt(0.025)
        .with_render_cursor(false)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    let mut draw = |ui: &mut Ui| {
                        state.drawn.clear();
                        let (_, changes) = carousel_with(
                            ui,
                            egui::Id::unique("multiple-carousel"),
                            COLORS.len(),
                            &mut state.page,
                            CarouselOptions {
                                height: 120.0,
                                infinite: state.infinite,
                                vertical: Some(state.vertical),
                                dot_placement: if state.vertical {
                                    CarouselDotPlacement::End
                                } else {
                                    CarouselDotPlacement::Bottom
                                },
                                arrows: true,
                                draggable: true,
                                speed: Duration::from_millis(180),
                                slides_to_show: 3,
                                slides_to_scroll: 2,
                                responsive: BREAKPOINTS,
                                prev_arrow: Some(CarouselArrow {
                                    label: "Previous slides",
                                    size: Some(28.0),
                                    paint: paint_arrow,
                                }),
                                next_arrow: Some(CarouselArrow {
                                    label: "Next slides",
                                    size: Some(28.0),
                                    paint: paint_arrow,
                                }),
                                ..Default::default()
                            },
                            state.command.take(),
                            |ui, index| {
                                state.drawn.push(index);
                                let rect = ui.max_rect();
                                ui.painter().rect_filled(rect, 0, COLORS[index]);
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    (index + 1).to_string(),
                                    FontId::proportional(18.0),
                                    Color32::WHITE,
                                );
                            },
                        );
                        if let Some(&settled) = changes.after_change.last() {
                            state.settled = Some(settled);
                        }
                    };
                    if state.custom_tokens {
                        ConfigProvider::new(Theme::LIGHT).show_with(
                            ui,
                            ThemeMetrics::current(ui),
                            ComponentTokens {
                                carousel: Some(CarouselTokens {
                                    arrow_offset: Some(16.0),
                                    dot_height: Some(6.0),
                                    dot_offset: Some(9.0),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            ComponentDefaults::default(),
                            draw,
                        );
                    } else {
                        draw(ui);
                    }
                });
            },
            state,
        )
}

/// Paint a custom arrow within its clickable bounds. Example: Next shows a plus sign.
fn paint_arrow(ui: &Ui, response: &Response, state: CarouselArrowState) {
    assert!(state.current_slide < state.slide_count);
    let center = response.rect.center();
    ui.painter().circle_filled(
        center,
        response.rect.width() * 0.5,
        Color32::from_rgb(23, 39, 69),
    );
    let glyph = if state.direction.x + state.direction.y > 0.0 {
        "+"
    } else {
        "−"
    };
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(14.0),
        Color32::WHITE,
    );
}

/// Verify finite steps, terminal dots, custom targets and live viewport breakpoints.
#[test]
fn carousel_multiple_finite_steps_and_responsive_rendering() {
    let mut ui = carousel_test(State::default());
    ui.run_steps(4);
    assert_eq!(ui.state().drawn, [0, 1, 2]);
    assert_eq!(
        ui.get_by_label("Next slides").rect().size(),
        vec2(28.0, 28.0)
    );
    assert!(ui.query_by_label("Previous slides").is_none());
    capture(&mut ui, "70-multiple");

    for target in [2, 3] {
        ui.get_by_label("Next slides").click();
        ui.run_steps(11);
        assert_eq!(ui.state().settled, Some(target));
    }
    assert_eq!(ui.state().drawn, [3, 4, 5]);
    assert!(ui.query_by_label("Next slides").is_none());
    let terminal_dot = ui.get_by_label("Slide 3");
    assert_ne!(terminal_dot.accesskit_node().is_selected(), Some(true));
    capture(&mut ui, "72-multiple-terminal");

    ui.get_by_label("Previous slides").click();
    ui.run_steps(11);
    assert_eq!(ui.state().page, 2);
    ui.set_size(vec2(400.0, 210.0));
    ui.run_steps(4);
    assert_eq!(ui.state().drawn, [2, 3]);
    assert!(ui.query_by_label("Slide 5").is_some());
    capture(&mut ui, "74-multiple-responsive");

    ui.get_by_label("Slide 5").click();
    ui.run_steps(11);
    assert_eq!(ui.state().drawn, [4, 5]);
    assert_eq!(ui.state().page, 4);
    assert!(ui.query_by_label("Next slides").is_none());
}

/// Verify the looping track, vertical drag and scoped arrow and dot geometry.
#[test]
fn carousel_multiple_loop_wrap_drag_and_tokens() {
    let mut ui = carousel_test(State {
        infinite: true,
        vertical: true,
        custom_tokens: true,
        ..Default::default()
    });
    ui.run_steps(4);
    let viewport = ui.get_by_label("Carousel").rect();
    let previous = ui.get_by_label("Previous slides").rect();
    assert_eq!(previous.top() - viewport.top(), 16.0);
    let dot = ui.get_by_label("Slide 1").rect();
    assert_eq!(viewport.right() - dot.center().x, 12.0);
    ui.get_by_label("Previous slides").click();
    ui.run_steps(11);
    assert_eq!(ui.state().drawn, [4, 5, 0]);
    assert_eq!(ui.state().settled, Some(4));

    ui.get_by_label("Carousel").focus();
    ui.run_steps(3);
    ui.key_press(Key::ArrowDown);
    ui.run_steps(11);
    assert_eq!(ui.state().drawn, [0, 1, 2]);

    let from = pos2(viewport.center().x + 45.0, viewport.center().y + 42.0);
    let to = from - vec2(0.0, 64.0);
    ui.hover_at(from);
    ui.step();
    ui.drag_at(from);
    ui.step();
    ui.hover_at(to);
    ui.step();
    ui.drop_at(to);
    ui.run_steps(11);
    assert_eq!(ui.state().drawn, [2, 3, 4]);
}

/// Match the browser's visible wrap. Example: Previous from 1 shows 5, 6 and 1 together.
#[test]
fn carousel_multiple_loop_wrap_is_visible_without_duplicate_slide_callbacks() {
    let mut ui = carousel_test(State {
        infinite: true,
        ..Default::default()
    });
    ui.run_steps(4);
    ui.get_by_label("Previous slides").click();
    ui.run_steps(11);
    assert_eq!(ui.state().drawn, [4, 5, 0]);
    capture(&mut ui, "76-multiple-loop");
    ui.get_by_label("Next slides").click();
    ui.run_steps(11);
    assert_eq!(ui.state().drawn, [0, 1, 2]);
}

/// Compare native visual states through the shared screenshot index.
fn capture(harness: &mut Harness<'_, State>, name: &str) {
    let image = harness.render().expect("render carousel");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("carousel");
        fs::create_dir_all(&folder).expect("create screenshot folder");
        let output = folder.join(format!("{name}.png"));
        let temporary = output.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("write screenshot");
        fs::rename(temporary, output).expect("publish screenshot");
    }
}
