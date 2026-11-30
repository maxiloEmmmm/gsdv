use std::{env, fs, path::PathBuf, time::Duration};

use egui::{Align2, Color32, FontId, Id, Ui, pos2};
use egui_antd::{
    CarouselAutoplay, CarouselDotPlacement, CarouselEffect, CarouselOptions, RadioButtonItem,
    carousel_with_command, radio_buttons,
};
use egui_kittest::{Harness, kittest::Queryable};

/// State for one official fixture, including both arrow carousels when present.
#[derive(Default)]
struct Fixture {
    /// Current slide of each mounted carousel.
    pages: [usize; 2],
    /// Official placement example starts at Top.
    placement: usize,
    /// Most recent completed slide reported by the first carousel.
    settled: Option<usize>,
}

const PLACEMENTS: [CarouselDotPlacement; 4] = [
    CarouselDotPlacement::Top,
    CarouselDotPlacement::Bottom,
    CarouselDotPlacement::Start,
    CarouselDotPlacement::End,
];

/// Drive the documented four-slide sample. Example: `fixture("fade")` varies the second slide's color.
fn fixture(mode: &'static str) -> Harness<'static, Fixture> {
    Harness::builder()
        .with_size([540.0, 380.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_step_dt(0.05)
        .with_context_setup(|ctx| {
            ctx.all_styles_mut(|style| style.visuals.panel_fill = Color32::WHITE)
        })
        .build_ui_state(
            move |ui, state: &mut Fixture| {
                let canvas = ui.ctx().content_rect();
                ui.ctx()
                    .layer_painter(egui::LayerId::background())
                    .rect_filled(canvas, 0, Color32::WHITE);
                ui.spacing_mut().item_spacing.y = 0.0;
                if mode == "placement" {
                    radio_buttons(
                        ui,
                        Id::unique("carousel placement"),
                        "Dot placement",
                        &["Top", "Bottom", "Start", "End"].map(RadioButtonItem::new),
                        &mut state.placement,
                        Default::default(),
                    );
                    ui.add_space(8.0);
                }
                let count = if mode == "arrows" { 2 } else { 1 };
                for position in 0..count {
                    if position == 1 {
                        ui.add_space(22.0);
                    }
                    let dot_placement = match (mode, position) {
                        ("placement", _) => PLACEMENTS[state.placement],
                        ("arrows", 1) => CarouselDotPlacement::Start,
                        _ => CarouselDotPlacement::Bottom,
                    };
                    let autoplay = match mode {
                        "autoplay" => Some(CarouselAutoplay::default()),
                        "dot-duration" => Some(CarouselAutoplay {
                            interval: Duration::from_secs(5),
                            dot_duration: true,
                        }),
                        _ => None,
                    };
                    let (_, changes) = carousel_with_command(
                        ui,
                        Id::unique(("official carousel", position)),
                        4,
                        &mut state.pages[position],
                        CarouselOptions {
                            arrows: mode == "arrows",
                            infinite: mode != "arrows",
                            dot_placement,
                            autoplay,
                            effect: if mode == "fade" {
                                CarouselEffect::Fade
                            } else {
                                CarouselEffect::Scroll
                            },
                            ..Default::default()
                        },
                        None,
                        |ui, index| draw_slide(ui, index, mode == "fade"),
                    );
                    if position == 0
                        && let Some(last) = changes.after_change.last()
                    {
                        state.settled = Some(*last);
                    }
                }
            },
            Fixture::default(),
        )
}

/// Fill the current slide. Example: slide 2 is red when sampling a crossfade.
fn draw_slide(ui: &mut Ui, index: usize, fade: bool) {
    let rect = ui.max_rect();
    let color = if fade && index == 1 {
        Color32::from_rgb(179, 76, 70)
    } else {
        Color32::from_rgb(54, 77, 121)
    };
    ui.painter().rect_filled(rect, 0, color);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        index + 1,
        FontId::proportional(16.0),
        Color32::WHITE,
    );
}

/// Render the current frame. Example: `six-fade.png` stores the settled second slide.
fn capture(harness: &mut Harness<'_, Fixture>, name: &str) -> image::RgbaImage {
    let image = harness.render().expect("render official carousel");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = PathBuf::from(root).join("carousel");
        fs::create_dir_all(&path).unwrap();
        image.save(path.join(format!("six-{name}.png"))).unwrap();
    }
    image
}

/// Check dot navigation and completion of the default 500 ms transition.
#[test]
fn carousel_official_basic() {
    let mut app = fixture("basic");
    app.run_steps(2);
    app.get_by_label("Slide 2").click();
    app.run_steps(15);
    assert_eq!(app.state().settled, Some(1));
    capture(&mut app, "basic");
}

/// Switch each indicator placement, then change the selected page vertically.
#[test]
fn carousel_official_placement() {
    let mut app = fixture("placement");
    app.run_steps(2);
    for (index, label) in ["Top", "Bottom", "Start", "End"].into_iter().enumerate() {
        app.get_by_label(label).click();
        app.run_steps(4);
        assert_eq!(app.state().placement, index);
        let area = app.get_by_label("Carousel").rect();
        let dot = app.get_by_label("Slide 1").rect();
        let offset = match index {
            0 => dot.center().y - area.top(),
            1 => area.bottom() - dot.center().y,
            2 => dot.center().x - area.left(),
            _ => area.right() - dot.center().x,
        };
        assert!((offset - 13.5).abs() < 0.05);
    }
    app.get_by_label("Slide 2").click();
    app.run_steps(15);
    assert_eq!(app.state().settled, Some(1));
    capture(&mut app, "placement");
}

/// Check the default autoplay actually advances and settles on the second page.
#[test]
fn carousel_official_autoplay() {
    let mut app = fixture("autoplay");
    app.run_steps(78);
    assert_eq!(app.state().settled, Some(1));
    capture(&mut app, "autoplay");
}

/// Compare the half-time opacity against Chrome and render the settled slide.
#[test]
fn carousel_official_fade() {
    let mut app = fixture("fade");
    app.run_steps(2);
    app.input_mut().time = Some(2.0);
    app.get_by_label("Slide 2").click();
    app.step();
    assert_eq!(app.state().pages[0], 1);
    app.input_mut().time = Some(2.25);
    app.step();
    let frame = capture(&mut app, "fade-mid");
    let measured = frame.get_pixel(100, 80).0;
    for (channel, expected) in measured.into_iter().zip([185_u8, 104, 101, 255]) {
        assert!(
            channel.abs_diff(expected) <= 4,
            "fade midpoint {measured:?}"
        );
    }
    app.input_mut().time = Some(2.6);
    app.step();
    assert_eq!(app.state().settled, Some(1));
    capture(&mut app, "fade");
}

/// Confirm horizontal and vertical arrows drive separate finite carousels.
#[test]
fn carousel_official_arrows() {
    let mut app = fixture("arrows");
    app.run_steps(2);
    assert!(app.query_by_label("Previous slide").is_none());
    for _ in 0..3 {
        let arrow = app
            .query_all_by_label("Next slide")
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .unwrap();
        arrow.click();
        app.run_steps(14);
    }
    assert_eq!(app.state().pages, [3, 0]);
    let next = app.get_by_label("Next slide");
    assert!((next.rect().center() - pos2(270.0, 334.0)).length() < 1.0);
    next.click();
    app.run_steps(14);
    assert_eq!(app.state().pages, [3, 1]);
    app.hover_at(pos2(270.0, 334.0));
    app.step();
    capture(&mut app, "arrows");
}

/// Check the five-second active bar at half time and after autoplay changes page.
#[test]
fn carousel_official_dot_duration() {
    let mut app = fixture("dot-duration");
    app.run_steps(50);
    let active = app.get_by_label("Slide 1").rect();
    let frame = capture(&mut app, "dot-duration-mid");
    let y = active.center().y as u32;
    let filled = (active.left() as u32..active.right() as u32)
        .filter(|x| frame.get_pixel(*x, y).0[0] > 240)
        .count();
    assert!(
        (15..=18).contains(&filled),
        "24-point bar filled by {filled} at halftime"
    );
    app.run_steps(65);
    assert_eq!(app.state().settled, Some(1));
    capture(&mut app, "dot-duration");
}
