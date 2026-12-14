#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

#[path = "../gallery/demos/official_icons.rs"]
#[allow(dead_code)]
mod icon_gallery;

use std::{env, fs, path::PathBuf};

use egui::{Color32, Key, Modifiers, Rect, Role};
use egui_antd::{
    ComponentDefaults, ComponentTokens, ConfigProvider, CustomIcon, IconColors, IconOptions,
    IconSprite, IconStyle, OfficialIcon, Theme, ThemeMetrics, TwoToneColor, get_two_tone_color,
    set_two_tone_color,
};
use egui_kittest::{Harness, kittest::Queryable};
use image::RgbaImage;
use resvg::{tiny_skia, usvg};

/// Exercise ID lookup, duplicate precedence, inherited paint and local definitions end to end.
#[test]
fn iconfont_resolves_symbol_ids_in_priority_order() {
    let base = IconSprite::from_svg(r##"<svg>
        <symbol id="design" viewBox="0 0 16 16"><rect width="16" height="16"/></symbol>
        <symbol id="design" viewBox="0 0 16 16"><rect width="16" height="16" fill="#ff0000"/></symbol>
        <symbol id="cart" viewBox="0 0 16 16"><rect width="16" height="16" fill="#ff0000"/></symbol>
    </svg>"##).unwrap();
    let overrides = IconSprite::from_svg(r##"<svg xmlns:xlink="http://www.w3.org/1999/xlink">
        <defs><path id="cart-path" d="M1 1H15V15H1Z" fill="#24bf5f"/></defs>
        <symbol id="cart" viewBox="0 0 16 16"><use xlink:href="#cart-path"/></symbol>
        <symbol id="wide" viewBox="0 0 32 16"><rect width="32" height="16" fill="currentColor"/></symbol>
    </svg>"##).unwrap();
    let color = Color32::from_rgb(24, 119, 242);
    let sprites = [overrides, base];
    let icons = ["design", "cart", "wide"].map(|name| {
        CustomIcon::from_sprites(&sprites, name, color)
            .unwrap()
            .unwrap()
    });
    assert!(
        CustomIcon::from_sprites(&sprites, "missing", color)
            .unwrap()
            .is_none()
    );
    assert!(IconSprite::from_svg("<not-svg/>").is_err());
    let mut harness = Harness::builder()
        .with_size([320.0, 120.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, icons| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.horizontal(|ui| {
                    for (icon, name) in icons.iter().zip(["design", "cart", "wide"]) {
                        icon.show(ui, 32.0, name);
                    }
                });
            },
            icons,
        );
    harness.run_steps(4);
    let bounds = ["design", "cart", "wide"]
        .map(|name| harness.get_by_role_and_label(Role::Image, name).rect());
    let image = harness.render().expect("paint offline symbols");
    assert_svg_color(&image, bounds[0], color.to_array());
    assert_svg_color(&image, bounds[1], [36, 191, 95, 255]);
    assert_svg_color(&image, bounds[2], color.to_array());
    assert_eq!(
        image
            .get_pixel(bounds[2].center().x as u32, bounds[2].top() as u32 + 2)
            .0,
        [255; 4]
    );

    if let Some(directory) = env::var_os("EGUI_ANTD_ICONFONT_FIXTURES") {
        let directory = PathBuf::from(directory);
        let load = |name| {
            IconSprite::from_svg(&fs::read_to_string(directory.join(name)).unwrap()).unwrap()
        };
        let single = [load("iconfont-single.svg")];
        let multiple = [load("iconfont-base.svg"), load("iconfont-overrides.svg")];
        let mut rows = [
            (
                &single[..],
                &["icon-tuichu", "icon-facebook", "icon-twitter"][..],
                "iconfont-single",
            ),
            (
                &multiple[..],
                &[
                    "icon-javascript",
                    "icon-java",
                    "icon-shoppingcart",
                    "icon-python",
                ][..],
                "iconfont-multiple",
            ),
        ];
        for (sprites, names, capture_name) in &mut rows {
            let icons: Vec<_> = names
                .iter()
                .map(|name| {
                    let color = if *name == "icon-facebook" {
                        color
                    } else {
                        Theme::LIGHT.text
                    };
                    CustomIcon::from_sprites(sprites, name, color)
                        .unwrap()
                        .unwrap()
                })
                .collect();
            let mut gallery = Harness::builder()
                .with_size([320.0, 120.0])
                .with_theme(egui::Theme::Light)
                .build_ui_state(
                    |ui, icons| {
                        ui.painter()
                            .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                        ui.horizontal(|ui| {
                            for (icon, name) in icons.iter().zip(names.iter()) {
                                icon.show(ui, 14.0, name);
                            }
                        });
                    },
                    icons,
                );
            gallery.run_steps(4);
            let image = screenshot(&mut gallery, capture_name);
            for name in names.iter() {
                let bounds = gallery.get_by_role_and_label(Role::Image, name).rect();
                let expected = match *name {
                    "icon-facebook" => color,
                    "icon-python" => Color32::from_gray(136),
                    _ => Theme::LIGHT.text,
                };
                assert_svg_color(&image, bounds, expected.to_array());
            }
        }
    }
}

/// Compare actual colors, sizing and accessible names with Ant's custom icon example.
#[test]
fn custom_icons_preserve_svg_colors_size_and_accessibility() {
    let mut harness = Harness::builder()
        .with_size([320.0, 120.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, _| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ConfigProvider::new(Theme::LIGHT).show(ui, icon_gallery::custom_icon_example);
            },
            (),
        );
    harness.run_steps(4);
    let heart = harness
        .get_by_role_and_label(Role::Image, "Pink heart")
        .rect();
    let panda = harness.get_by_role_and_label(Role::Image, "Panda").rect();
    assert_eq!(heart.size(), egui::Vec2::splat(14.0));
    assert_eq!(panda.size(), egui::Vec2::splat(32.0));
    let frame = screenshot(&mut harness, "custom-svg");
    assert_svg_color(&frame, heart, [255, 105, 180, 255]);
    for color in [
        [107, 103, 110, 255],
        [255, 235, 210, 255],
        [70, 70, 85, 255],
    ] {
        assert_svg_color(&frame, panda, color);
    }
    let texture_count = harness.ctx.tex_manager().read().num_allocated();
    harness.run_steps(4);
    assert_eq!(
        texture_count,
        harness.ctx.tex_manager().read().num_allocated()
    );
    assert_eq!(frame, harness.render().expect("repeat native frame"));
}

/// Find a fully covered icon pixel. Example: a multicolor panda contains #6b676e.
fn assert_svg_color(frame: &RgbaImage, rect: Rect, color: [u8; 4]) {
    let (left, top) = (rect.min.x as u32, rect.min.y as u32);
    let (right, bottom) = (rect.max.x as u32, rect.max.y as u32);
    assert!(
        (top..bottom).any(|y| (left..right).any(|x| frame.get_pixel(x, y).0 == color)),
        "no fully covered pixel with {color:?} in {rect:?}",
    );
}

/// Verify the complete official assets are discoverable and all produce visible raster pixels.
#[test]
fn official_icon_assets_render() {
    let options = usvg::Options::default();
    for (style, expected) in [
        (IconStyle::Outlined, 447),
        (IconStyle::Filled, 251),
        (IconStyle::TwoTone, 150),
    ] {
        let icons = OfficialIcon::all(style);
        assert_eq!(icons.len(), expected, "{style:?}");
        assert!(icons.windows(2).all(|pair| pair[0].name() < pair[1].name()));
        for icon in icons {
            let found = OfficialIcon::find(icon.name(), style).expect("catalog lookup");
            assert_eq!(found.style(), style);
            assert_eq!(found.svg(), icon.svg());

            let tree = usvg::Tree::from_str(found.svg(), &options)
                .unwrap_or_else(|error| panic!("{style:?} {}: {error}", icon.name()));
            let mut pixmap = tiny_skia::Pixmap::new(32, 32).expect("32-pixel raster");
            let scale = 32.0 / tree.size().width().max(tree.size().height());
            resvg::render(
                &tree,
                tiny_skia::Transform::from_scale(scale, scale),
                &mut pixmap.as_mut(),
            );
            assert!(
                pixmap.pixels().iter().any(|pixel| pixel.alpha() > 0),
                "{style:?} {} produced no pixels",
                icon.name()
            );
        }
    }
}

/// Test the native route using a real search, style selection, clipboard and capture.
#[test]
fn icon_gallery_search_and_styles() {
    let mut harness = Harness::builder()
        .with_size([740.0, 610.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("icon")
        });
    harness.run_steps(3);

    harness.get_by_label("447 icons");
    screenshot(&mut harness, "outlined");
    harness.get_by_label("Filled").click();
    harness.run_steps(3);
    harness.get_by_label("251 icons");
    screenshot(&mut harness, "filled");
    harness.get_by_label("Two Tone").click();
    harness.run_steps(3);
    harness.get_by_label("150 icons");
    screenshot(&mut harness, "two-tone");

    harness.get_by_label("Search icons").click();
    harness.step();
    harness.get_by_label("Search icons").type_text("heart");
    harness.run_steps(3);
    let heart = harness.get_by_role_and_label(Role::Button, "heart").rect();
    let frame = screenshot(&mut harness, "search-heart");
    assert_glyph_pixel(&frame, heart, [22, 119, 255, 255]);
    assert_glyph_pixel(&frame, heart, [230, 244, 255, 255]);

    harness.get_by_role_and_label(Role::Button, "heart").click();
    harness.step();
    assert!(
        harness.output().platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == "heart")
        )
    );
    harness.run_steps(2);
    harness.get_by_label("Copied heart");

    harness.get_by_label("Search icons").click();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.step();
    harness
        .get_by_label("Search icons")
        .type_text("zz-no-such-icon");
    harness.run_steps(3);
    harness.get_by_label("No icons match this search");
    screenshot(&mut harness, "search-empty");
    harness.get_by_label("Clear icon search").click();
    harness.run_steps(3);
    harness.get_by_label("150 icons");
}

/// Verify clockwise rotation, one-second spin, motion gating and two-tone palette precedence.
#[test]
fn icon_options_render_rotation_motion_and_two_tone_colors() {
    let global = TwoToneColor::Primary(Color32::from_rgb(235, 47, 150));
    let local = TwoToneColor::Colors(IconColors {
        primary: Color32::from_rgb(82, 196, 26),
        secondary: Color32::from_rgb(24, 73, 92),
    });
    let mut harness = Harness::builder()
        .with_size([440.0, 180.0])
        .with_pixels_per_point(1.0)
        .with_step_dt(0.25)
        .build_ui_state(
            |ui, motion| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    ThemeMetrics {
                        motion: *motion,
                        ..ThemeMetrics::NORMAL
                    },
                    ComponentTokens::current(ui),
                    ComponentDefaults::default(),
                    |ui| {
                        ui.horizontal(|ui| {
                            let arrow =
                                OfficialIcon::find("arrow-right", IconStyle::Outlined).unwrap();
                            let heart = OfficialIcon::find("heart", IconStyle::TwoTone).unwrap();
                            arrow
                                .show_with(
                                    ui,
                                    48.0,
                                    IconOptions {
                                        rotate: 90.0,
                                        ..Default::default()
                                    },
                                )
                                .accessible_name("Static arrow");
                            arrow
                                .show_with(
                                    ui,
                                    48.0,
                                    IconOptions {
                                        spin: true,
                                        rotate: 90.0,
                                        ..Default::default()
                                    },
                                )
                                .accessible_name("Spinning arrow");
                            heart.show(ui, 48.0).accessible_name("Global heart");
                            heart
                                .show_with(
                                    ui,
                                    48.0,
                                    IconOptions {
                                        two_tone_color: Some(local),
                                        ..Default::default()
                                    },
                                )
                                .accessible_name("Local heart");
                        });
                    },
                );
            },
            false,
        );
    assert_eq!(
        get_two_tone_color(&harness.ctx),
        TwoToneColor::Primary(Color32::from_rgb(22, 119, 255))
    );
    harness.run_steps(3);
    let static_arrow = harness.get_by_label("Static arrow").rect();
    let spinning = harness.get_by_label("Spinning arrow").rect();
    let global_heart = harness.get_by_label("Global heart").rect();
    let local_heart = harness.get_by_label("Local heart").rect();
    let default = screenshot(&mut harness, "options-default");
    let glyph = |frame: &RgbaImage, rect: Rect| {
        image::imageops::crop_imm(frame, rect.left() as u32, rect.top() as u32, 48, 48).to_image()
    };
    let rotated = glyph(&default, static_arrow);
    assert_eq!(rotated, glyph(&default, spinning));
    assert!(rotated.get_pixel(15, 34)[0] < 100);
    assert!(rotated.get_pixel(15, 12)[0] > 240);
    assert!(
        glyph(&default, global_heart)
            .pixels()
            .any(|p| p.0 == [230, 244, 255, 255])
    );
    set_two_tone_color(&harness.ctx, global);
    harness.run_steps(2);
    let custom = screenshot(&mut harness, "options-two-tone");
    for (rect, colors) in [
        (global_heart, global.colors()),
        (local_heart, local.colors()),
    ] {
        let crop = glyph(&custom, rect);
        for color in [colors.primary, colors.secondary] {
            assert!(
                crop.pixels().any(|p| p.0 == color.to_array()),
                "missing {color:?}"
            );
        }
    }
    assert_eq!(get_two_tone_color(&harness.ctx), global);
    *harness.state_mut() = true;
    harness.step();
    let start = screenshot(&mut harness, "spin-start");
    let texture_count = harness.ctx.tex_manager().read().num_allocated();
    harness.step();
    assert_eq!(
        texture_count,
        harness.ctx.tex_manager().read().num_allocated(),
        "spin reuses the SVG texture"
    );
    let quarter = screenshot(&mut harness, "spin-quarter");
    assert_ne!(glyph(&start, spinning), glyph(&quarter, spinning));
    assert_eq!(glyph(&start, static_arrow), glyph(&quarter, static_arrow));
    harness.run_steps(3);
    let full = harness.render().expect("render after one turn");
    assert_eq!(glyph(&start, spinning), glyph(&full, spinning));
    *harness.state_mut() = false;
    harness.run_steps(3);
    let stopped = screenshot(&mut harness, "spin-reduced-motion");
    harness.run_steps(3);
    let restored = harness.render().expect("render with motion disabled");
    assert_eq!(glyph(&stopped, spinning), glyph(&restored, spinning));
    assert_eq!(glyph(&stopped, spinning), rotated);
}

/// Verify a full-coverage SVG path color in the glyph area of a gallery tile.
fn assert_glyph_pixel(frame: &RgbaImage, tile: Rect, color: [u8; 4]) {
    let center_x = tile.center().x.round() as u32;
    let top = tile.top().round() as u32;
    assert!(
        (top + 10..top + 34).any(|row| {
            (center_x - 12..center_x + 12).any(|column| frame.get_pixel(column, row).0 == color)
        }),
        "icon tile has no fully covered pixel with color {color:?}",
    );
}

/// Save a rendering into the icon component folder when captures are requested.
fn screenshot(harness: &mut Harness<'_, impl Sized>, state: &str) -> RgbaImage {
    let image = harness.render().expect("render official icon gallery");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(directory).join("icon");
        fs::create_dir_all(&directory).expect("create icon capture directory");
        image
            .save(directory.join(format!("{state}.png")))
            .expect("save icon capture");
    }
    image
}

/// Validate the six official variants, the two animated glyphs and all three independent two-tone colors.
#[test]
fn official_mixed_and_two_tone_rows() {
    for two_tone in [false, true] {
        let mut h = Harness::builder()
            .with_size([320.0, 112.0])
            .with_step_dt(1.0 / 60.0)
            .build_ui(move |ui| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                icon_gallery::official_row(ui, two_tone);
            });
        h.run_steps(3);
        let nodes: Vec<_> = h.query_all_by_role(Role::Image).map(|n| n.rect()).collect();
        assert_eq!(nodes.len(), if two_tone { 3 } else { 6 });
        for pair in nodes.windows(2) {
            assert_eq!(pair[1].left() - pair[0].right(), 8.0);
        }
        let frame = screenshot(
            &mut h,
            if two_tone {
                "two-tone-official"
            } else {
                "basic-official"
            },
        );
        let region = |img: &RgbaImage, r: Rect| -> Vec<image::Rgba<u8>> {
            image::imageops::crop_imm(
                img,
                r.left() as u32,
                r.top() as u32,
                r.width() as u32,
                r.height() as u32,
            )
            .to_image()
            .pixels()
            .copied()
            .collect()
        };
        if two_tone {
            for (r, palette) in nodes
                .iter()
                .zip([[22u8, 119, 255], [235, 47, 150], [82, 196, 26]])
            {
                let p = region(&frame, *r);
                assert!(
                    p.iter()
                        .any(|pixel| (0..3).all(|i| pixel[i].abs_diff(palette[i]) < 40)),
                    "palette {palette:?}"
                );
            }
        } else {
            assert_ne!(region(&frame, nodes[2]), region(&frame, nodes[4]));
            h.run_steps(11);
            let later = h.render().unwrap();
            for (i, r) in nodes.iter().enumerate() {
                assert_eq!(region(&frame, *r) != region(&later, *r), matches!(i, 3 | 5));
            }
        }
    }
}
