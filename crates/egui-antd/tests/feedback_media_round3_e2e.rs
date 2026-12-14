use std::{env, fs, path::PathBuf};

use egui::{Color32, Key, Role, Stroke, Ui, vec2};
use egui_antd::{
    Button, ConfigProvider, IconPlacement, IconStyle, ImagePreviewPresentation, Input,
    OfficialIcon, PopupBehavior, PopupOptions, PopupTrigger, QrCode, QrCodeCorrection, QrCodeIcon,
    QrCodeOptions, QrCodeStatus, TagPresentation, Theme, WatermarkLine, WatermarkOptions,
    popover_on, segmented, watermark, watermark_with,
};
use egui_kittest::{Harness, kittest::Queryable};

const URL: &str = "https://ant.design/";
const LONG_URL: &str = "https://gw.alipayobjects.com/zos/rmsportal/KDpgvguMpGfqaHPjicRK.svg";

/// Render the raster and vector exports side by side and compare their device pixels.
#[test]
fn official_qr_raster_and_vector() {
    use egui_antd::{ImageOptions, ImagePreviewItem, image_with};

    let mut harness = canvas(
        |ui, textures: &mut Option<[egui::TextureHandle; 2]>| {
            let textures = textures.get_or_insert_with(|| qr_export_textures(ui.ctx()));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (index, texture) in textures.iter().enumerate() {
                    egui::Frame::new()
                        .stroke(Stroke::new(1.0, Color32::from_gray(240)))
                        .corner_radius(8)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            image_with(
                                ui,
                                egui::Id::unique(("QR renderer", index)),
                                ImagePreviewItem {
                                    texture: texture.id(),
                                    size: vec2(134.0, 134.0),
                                    label: ["Raster QR code", "Vector QR code"][index],
                                },
                                &mut false,
                                ImageOptions {
                                    preview: false,
                                    ..Default::default()
                                },
                                ImagePreviewPresentation::default(),
                            );
                        });
                }
            });
        },
        None,
    );
    let frame = capture(&mut harness, "qr-code", "type");
    let raster = harness.get_by_label("Raster QR code").rect().min;
    let vector = harness.get_by_label("Vector QR code").rect().min;
    let crop = |min: egui::Pos2| frame.view(min.x as u32, min.y as u32, 134, 134).to_image();
    assert_eq!(crop(raster), crop(vector));
    assert!(crop(raster).pixels().any(|pixel| pixel.0 == [0, 0, 0, 255]));
}

/// Prepare textures from independent export methods. Example: SVG paths rasterize to the same symbol as PNG.
fn qr_export_textures(ctx: &egui::Context) -> [egui::TextureHandle; 2] {
    let code = QrCode::new(URL.as_bytes()).unwrap();
    let png = image::load_from_memory(&code.to_png(0, 4).unwrap())
        .unwrap()
        .to_rgba8();
    let tree = resvg::usvg::Tree::from_str(&code.to_svg(0), &Default::default()).unwrap();
    let mut svg = resvg::tiny_skia::Pixmap::new(png.width(), png.height()).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(4.0, 4.0),
        &mut svg.as_mut(),
    );
    assert_eq!(png.as_raw(), svg.data());
    let size = [png.width() as usize, png.height() as usize];
    [png.as_raw().as_slice(), svg.data()].map(|pixels| {
        let image = egui::ColorImage::from_rgba_premultiplied(size, pixels);
        ctx.load_texture("exported QR code", image, egui::TextureOptions::NEAREST)
    })
}

/// Render the actual QR options for color and semantic root styling.
#[test]
fn official_qr_colors_and_styles() {
    for demo in ["customColor", "style-class"] {
        let mut harness = canvas(
            move |ui, texture: &mut Option<egui::TextureHandle>| {
                if demo == "style-class" && texture.is_none() {
                    *texture = official_svg_texture(ui.ctx(), "official-ant-logo.svg");
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    if demo == "customColor" {
                        let code = QrCode::new(URL.as_bytes()).unwrap();
                        for (color, background) in [
                            (Color32::from_rgb(56, 158, 13), Color32::WHITE),
                            (Color32::from_rgb(9, 88, 217), Color32::from_gray(245)),
                        ] {
                            code.show_with(
                                ui,
                                160.0,
                                QrCodeOptions {
                                    color: Some(color),
                                    background: Some(background),
                                    ..Default::default()
                                },
                                None,
                                None,
                            );
                        }
                    } else {
                        let code =
                            QrCode::with_error_correction(URL.as_bytes(), QrCodeCorrection::H)
                                .unwrap();
                        for (color, marked) in [
                            (Color32::from_rgb(24, 144, 255), false),
                            (Color32::from_rgb(255, 77, 79), true),
                        ] {
                            code.show_with(
                                ui,
                                160.0,
                                QrCodeOptions {
                                    border: Some(Stroke::new(2.0, color)),
                                    radius: Some(8),
                                    padding: Some(16.0),
                                    background: Some(color.gamma_multiply(0.1)),
                                    logo: texture.as_ref().filter(|_| marked).map(|texture| {
                                        egui_antd::QrCodeLogo {
                                            texture: texture.id(),
                                            size: 40.0,
                                        }
                                    }),
                                    ..Default::default()
                                },
                                (marked && texture.is_none()).then(|| ant_icon(40.0)),
                                None,
                            );
                        }
                    }
                });
            },
            None,
        );
        let image = capture(&mut harness, "qr-code", demo);
        let color = if demo == "customColor" {
            [56, 158, 13, 255]
        } else {
            [255, 77, 79, 255]
        };
        assert!(image.pixels().any(|p| p.0 == color));
        assert_eq!(harness.query_all_by_label("QR code").count(), 2);
    }
}

/// Resize the QR mark from 160 to 170 through the real buttons.
#[test]
fn official_qr_size() {
    let mut harness = canvas(
        |ui, size: &mut f32| {
            ui.horizontal(|ui| {
                if ui
                    .add(
                        Button::new("Smaller")
                            .icon(outlined("minus"), IconPlacement::Start)
                            .enabled(*size > 48.0),
                    )
                    .clicked()
                {
                    *size = (*size - 10.0).max(48.0);
                }
                if ui
                    .add(
                        Button::new("Larger")
                            .icon(outlined("plus"), IconPlacement::Start)
                            .enabled(*size < 300.0),
                    )
                    .clicked()
                {
                    *size = (*size + 10.0).min(300.0);
                }
            });
            ui.add_space(8.0);
            QrCode::with_error_correction(URL.as_bytes(), QrCodeCorrection::H)
                .unwrap()
                .show_with(
                    ui,
                    *size,
                    QrCodeOptions::default(),
                    Some(ant_icon(*size / 4.0)),
                    None,
                );
        },
        160.0,
    );
    capture(&mut harness, "qr-code", "customSize");
    harness.get_by_label("Larger").click();
    harness.run_steps(4);
    assert_eq!(harness.get_by_label("QR code").rect().width(), 170.0);
    capture(&mut harness, "qr-code", "customSize-larger");
    harness.get_by_label("Smaller").click();
    harness.run_steps(4);
    assert_eq!(harness.get_by_label("QR code").rect().width(), 160.0);
}

/// Enter a new payload and verify that the device-pixel code updates in place.
#[test]
fn official_qr_live_value() {
    let mut harness = canvas(
        |ui, text: &mut String| {
            QrCode::new(if text.is_empty() {
                b"-"
            } else {
                text.as_bytes()
            })
            .unwrap()
            .show(ui, 160.0);
            ui.add(
                Input::new(text)
                    .placeholder("-")
                    .max_length(60)
                    .width(160.0),
            );
        },
        URL.to_owned(),
    );
    let initial = capture(&mut harness, "qr-code", "base");
    let field = harness.get_by_role(Role::TextInput);
    field.click();
    harness.key_press(Key::End);
    harness.run_steps(2);
    harness.get_by_role(Role::TextInput).type_text("demo");
    harness.run_steps(4);
    let changed = capture(&mut harness, "qr-code", "base-changed");
    assert_eq!(harness.state(), "https://ant.design/demo");
    assert_ne!(
        initial.view(30, 30, 130, 130).to_image(),
        changed.view(30, 30, 130, 130).to_image()
    );
}

/// Compare the corrected QR matrix after selecting each of the four error levels.
#[test]
fn official_qr_levels() {
    let mut harness = canvas(
        |ui, selected: &mut usize| {
            let correction = [
                QrCodeCorrection::L,
                QrCodeCorrection::M,
                QrCodeCorrection::Q,
                QrCodeCorrection::H,
            ][*selected];
            QrCode::with_boosted_error_correction(LONG_URL.as_bytes(), correction)
                .unwrap()
                .show(ui, 160.0);
            ui.add_space(8.0);
            segmented(ui, &["L", "M", "Q", "H"], selected);
        },
        0,
    );
    let initial = capture(&mut harness, "qr-code", "errorlevel");
    for (index, label) in ["M", "Q", "H"].into_iter().enumerate() {
        harness.get_by_label(label).click();
        harness.run_steps(4);
        assert_eq!(*harness.state(), index + 1);
        let frame = capture(&mut harness, "qr-code", &format!("errorlevel-{label}"));
        assert_ne!(
            initial.view(30, 30, 130, 130).to_image(),
            frame.view(30, 30, 130, 130).to_image()
        );
    }
}

/// Render all three overlays and observe the real Refresh callback.
#[test]
fn official_qr_status() {
    let mut harness = canvas(
        |ui, refreshed: &mut bool| {
            let code = QrCode::new(b"https://ant.design").unwrap();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for status in [
                    QrCodeStatus::Loading,
                    QrCodeStatus::Expired,
                    QrCodeStatus::Scanned,
                ] {
                    *refreshed |= code
                        .show_with(
                            ui,
                            160.0,
                            QrCodeOptions {
                                status,
                                refresh: true,
                                ..Default::default()
                            },
                            None,
                            None,
                        )
                        .changed();
                }
            });
        },
        false,
    );
    harness.get_by_label("Scanned");
    harness.get_by_label("QR code expired");
    capture(&mut harness, "qr-code", "status");
    harness.get_by_label("Refresh").click();
    harness.run_steps(4);
    assert!(*harness.state());
}

/// Open an actual borderless QRCode inside a pointer-triggered Popover.
#[test]
fn official_qr_popover() {
    let mut harness = canvas(
        |ui, _: &mut ()| {
            let anchor = ui.add(Button::primary("Hover me"));
            popover_on(
                ui,
                &anchor,
                PopupOptions {
                    trigger: PopupTrigger::Hover,
                    ..Default::default()
                },
                PopupBehavior::default(),
                None,
                |ui| {
                    QrCode::new(b"https://ant.design").unwrap().show_with(
                        ui,
                        160.0,
                        QrCodeOptions {
                            bordered: false,
                            ..Default::default()
                        },
                        None,
                        None,
                    );
                },
            );
        },
        (),
    );
    capture(&mut harness, "qr-code", "Popover");
    harness.hover_at(harness.get_by_label("Hover me").rect().center());
    harness.run_steps(8);
    harness.get_by_label("QR code");
    capture(&mut harness, "qr-code", "Popover-open");
}

/// Exercise both exports through a format selector and the download button.
#[test]
fn official_qr_download() {
    let directory = QrExportDirectory::new();
    let path = directory.0.clone();
    let mut harness = canvas(
        move |ui, state: &mut usize| {
            let code = QrCode::with_error_correction(URL.as_bytes(), QrCodeCorrection::H).unwrap();
            segmented(ui, &["canvas", "svg"], state);
            code.show_with(
                ui,
                160.0,
                QrCodeOptions::default(),
                Some(ant_icon(40.0)),
                None,
            );
            ui.add_space(8.0);
            if ui.add(Button::primary("Download")).clicked() {
                if *state == 0 {
                    fs::write(path.join("QRCode.png"), code.to_png(4, 4).unwrap()).unwrap();
                } else {
                    fs::write(path.join("QRCode.svg"), code.to_svg(4)).unwrap();
                }
            }
        },
        0,
    );
    capture(&mut harness, "qr-code", "download");
    harness.get_by_label("Download").click();
    harness.run_steps(4);
    let png = fs::read(directory.0.join("QRCode.png")).unwrap();
    let image = image::load_from_memory(&png).unwrap().to_luma8();
    assert!(image.pixels().any(|p| p.0 == [0]));
    assert_eq!(image.get_pixel(0, 0).0, [255]);
    harness.get_by_label("svg").click();
    harness.run_steps(4);
    capture(&mut harness, "qr-code", "download-svg");
    harness.get_by_label("Download").click();
    harness.run_steps(4);
    let svg = fs::read(directory.0.join("QRCode.svg")).unwrap();
    let tree = resvg::usvg::Tree::from_data(&svg, &Default::default()).unwrap();
    assert_eq!(tree.size().width() as u32 * 4, image.width());
}

/// Temporary directory owned by the native QR download fixture.
struct QrExportDirectory(PathBuf);

impl QrExportDirectory {
    /// Create an isolated output directory for one execution.
    fn new() -> Self {
        let name = format!("egui-antd-qr-export-{}", std::process::id());
        let path = env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for QrExportDirectory {
    /// Remove the fixture output after its contents have been checked.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Paint default and live-edited Watermarks and verify that edited content changes the tile.
#[test]
fn official_watermarks() {
    let mut basic = canvas(
        |ui, _: &mut ()| {
            watermark(ui, "Ant Design", |ui| {
                ui.allocate_space(vec2(ui.available_width(), 500.0))
            });
        },
        (),
    );
    let base = capture(&mut basic, "watermark", "basic");
    assert!(base.pixels().any(|p| p.0[0] < 240));
    assert_eq!(base.get_pixel(60, 580).0, [255; 4]);
}

/// Editable watermark form data shared with its preview.
struct WatermarkForm {
    /// Text painted in every tile.
    text: String,
    /// Watermark foreground controls.
    color: Color32,
    /// Glyph size in points.
    font: f64,
    /// Watermark priority relative to the photo at 10.
    z_index: f64,
    /// Clockwise tilt in degrees.
    angle: f64,
    /// Horizontal and vertical tile gaps.
    gap: [f64; 2],
    /// Explicit origin offsets when an editor has a value.
    offset: [Option<f64>; 2],
    /// Source image loaded by the host.
    photo: Option<egui::TextureHandle>,
}

/// Update every field of the official Custom configuration and compare settled renderings.
#[test]
fn official_watermark_configuration() {
    let mut harness = canvas(
        |ui, form: &mut WatermarkForm| {
            let bounds = ui.available_rect_before_wrap();
            let split = bounds.right() - 280.0;
            let left = bounds.with_max_x(split - 16.0);
            let right = bounds.with_min_x(split + 17.0);
            ui.painter().vline(
                split,
                bounds.y_range(),
                Stroke::new(1.0, Color32::from_gray(238)),
            );
            // Draw settings first, so a single interaction is reflected by the next painted frame.
            let mut settings = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("watermark settings")
                    .max_rect(right),
            );
            watermark_settings(&mut settings, form);
            let mut preview = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("watermark preview")
                    .max_rect(left),
            );
            paint_watermark_preview(&mut preview, form);
        },
        WatermarkForm {
            text: "Ant Design".to_owned(),
            color: Color32::from_black_alpha(38),
            font: 16.0,
            z_index: 11.0,
            angle: -22.0,
            gap: [100.0, 100.0],
            offset: [None, None],
            photo: None,
        },
    );
    let initial = capture(&mut harness, "watermark", "custom");
    harness
        .get_by_role_and_label(Role::TextInput, "Content")
        .click();
    harness.key_press(Key::End);
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, "Content")
        .type_text(" Review");
    harness.run_steps(4);
    let mut previous = capture(&mut harness, "watermark", "custom-content");
    assert_eq!(harness.state().text, "Ant Design Review");
    assert_ne!(watermark_crop(&initial), watermark_crop(&previous));

    harness.get_by_role_and_label(Role::Button, "Color").click();
    harness.run_steps(5);
    edit_watermark_field(&mut harness, "Hex color", "f01234");
    assert_ne!(harness.state().color, Color32::from_black_alpha(38));
    harness.key_press(Key::Escape);
    harness.run_steps(5);
    previous = assert_changed_watermark(&mut harness, previous, "custom-color");

    for (label, value, stem) in [
        ("FontSize", 26.0, "custom-font"),
        ("zIndex", 5.0, "custom-layer"),
        ("Rotate", 15.0, "custom-rotate"),
    ] {
        harness
            .get_by_role_and_label(Role::Slider, label)
            .set_value_accesskit(value);
        harness.run_steps(5);
        let current = harness.state();
        assert_eq!(
            match label {
                "FontSize" => current.font,
                "zIndex" => current.z_index,
                _ => current.angle,
            },
            value
        );
        previous = assert_changed_watermark(&mut harness, previous, stem);
    }
    for (label, value) in [
        ("gapX", "80"),
        ("gapY", "70"),
        ("offsetLeft", "55"),
        ("offsetTop", "46"),
    ] {
        edit_watermark_field(&mut harness, label, value);
    }
    assert_eq!(harness.state().gap, [80.0, 70.0]);
    assert_eq!(harness.state().offset, [Some(55.0), Some(46.0)]);
    assert_changed_watermark(&mut harness, previous, "custom-spacing");
}

/// Display the same controlled fields as the browser configuration.
fn watermark_settings(ui: &mut Ui, form: &mut WatermarkForm) {
    use egui_antd::{
        InputNumberFieldOptions, TextKind, color_picker, input_number_field, input_number_optional,
        slider, typography,
    };
    typography(ui, TextKind::Body, "Content");
    ui.add(
        Input::new(&mut form.text)
            .placeholder("Please enter")
            .width(ui.available_width()),
    )
    .accessible_name("Content");
    ui.add_space(12.0);
    typography(ui, TextKind::Body, "Color");
    color_picker(ui, "Color", &mut form.color);
    for (label, value, limits) in [
        ("FontSize", &mut form.font, 1.0..=100.0),
        ("zIndex", &mut form.z_index, 0.0..=100.0),
        ("Rotate", &mut form.angle, -180.0..=180.0),
    ] {
        ui.add_space(12.0);
        typography(ui, TextKind::Body, label);
        slider(ui, label, value, limits);
    }
    ui.add_space(12.0);
    typography(ui, TextKind::Body, "Gap");
    ui.horizontal(|ui| {
        for (value, label) in form.gap.iter_mut().zip(["gapX", "gapY"]) {
            input_number_field(
                ui,
                label,
                value,
                0.0..=500.0,
                InputNumberFieldOptions {
                    width: 123.0,
                    hide_label: true,
                    placeholder: label,
                    ..Default::default()
                },
            );
        }
    });
    ui.add_space(12.0);
    typography(ui, TextKind::Body, "Offset");
    ui.horizontal(|ui| {
        for (value, label) in form.offset.iter_mut().zip(["offsetLeft", "offsetTop"]) {
            input_number_optional(
                ui,
                label,
                value,
                -500.0..=500.0,
                InputNumberFieldOptions {
                    width: 123.0,
                    hide_label: true,
                    placeholder: label,
                    ..Default::default()
                },
            );
        }
    });
}

/// Reproduce the document and paint the image above lower-priority marks.
fn paint_watermark_preview(ui: &mut Ui, form: &mut WatermarkForm) {
    use egui_antd::{TextKind, WatermarkFont, typography};
    if form.photo.is_none() {
        let local = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/egui-antd/reference/antd-6.7.2/official-watermark-image");
        let pixels = fs::read(local)
            .ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok());
        form.photo = Some(if let Some(pixels) = pixels {
            let rgba = pixels.to_rgba8();
            ui.ctx().load_texture(
                "Official Watermark illustration",
                egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        } else {
            image_fixture(ui.ctx(), [40, 106, 183])
        });
    }
    let photo = form.photo.as_ref().unwrap();
    let gap = vec2(form.gap[0] as f32, form.gap[1] as f32);
    let offset = form.offset.iter().any(Option::is_some).then(|| {
        vec2(
            form.offset[0].map_or(gap.x / 2.0, |value| value as f32),
            form.offset[1].map_or(gap.y / 2.0, |value| value as f32),
        )
    });
    let options = WatermarkOptions {
        lines: &[WatermarkLine {
            text: &form.text,
            font: None,
        }],
        rotate: form.angle as f32,
        gap,
        offset,
        font: WatermarkFont {
            font: egui::FontId::proportional(form.font as f32),
            color: form.color,
            ..Default::default()
        },
        ..Default::default()
    };
    let contents = watermark_with(ui, options, |ui| {
        ui.set_width(ui.available_width());
        for paragraph in [
            "The light-speed iteration of the digital world makes products more complex. However, human consciousness and attention resources are limited. Facing this design contradiction, the pursuit of natural interaction will be the consistent direction of Ant Design.",
            "Natural user cognition: According to cognitive psychology, about 80% of external information is obtained through visual channels. The most important visual elements in the interface design, including layout, colors, illustrations, icons, etc., should fully absorb the laws of nature, thereby reducing the user's cognitive cost and bringing authentic and smooth feelings. In some scenarios, opportunely adding other sensory channels such as hearing, touch can create a richer and more natural product experience.",
            "Natural user behavior: In the interaction with the system, the designer should fully understand the relationship between users, system roles, and task objectives, and also contextually organize system functions and services. At the same time, a series of methods such as behavior analysis, artificial intelligence and sensors could be applied to assist users to make effective decisions and reduce extra operations of users, to save users' mental and physical resources and make human-computer interaction more natural.",
        ] {
            typography(ui, TextKind::Body, paragraph);
            ui.add_space(9.0);
        }
        let width = ui.available_width();
        let (_, rect) = ui.allocate_space(vec2(width, width * 864.0 / 1748.0));
        if form.z_index >= 10.0 {
            paint_watermark_illustration(ui, rect, photo.id());
        }
        rect
    });
    if form.z_index < 10.0 {
        paint_watermark_illustration(ui, contents.inner, photo.id());
    }
}

/// Paint the official illustration at its original aspect ratio.
fn paint_watermark_illustration(ui: &Ui, rect: egui::Rect, texture: egui::TextureId) {
    ui.painter().image(
        texture,
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

/// Replace the focused color or number editor and commit the value.
fn edit_watermark_field(harness: &mut Harness<'_, WatermarkForm>, label: &str, value: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(3);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    harness.run_steps(2);
    harness.get_by_label(label).type_text(value);
    harness.run_steps(3);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
}

/// Compare the preview only, since editing also changes the form.
fn watermark_crop(frame: &image::RgbaImage) -> image::RgbaImage {
    frame.view(16, 24, 575, 590).to_image()
}

/// Capture one setting and confirm it changed the painted watermark.
fn assert_changed_watermark(
    harness: &mut Harness<'_, WatermarkForm>,
    previous: image::RgbaImage,
    stem: &str,
) -> image::RgbaImage {
    let changed = capture(harness, "watermark", stem);
    assert_ne!(
        watermark_crop(&previous),
        watermark_crop(&changed),
        "{stem}"
    );
    changed
}

/// Draw each semantic status in the three Tag variants and sample the motion icon.
#[test]
fn official_tag_status() {
    use egui_antd::{
        DividerOptions, TagOptions, TagPresentation, TagVariant, divider_with, tag_with,
    };

    let mut harness = canvas(
        |ui, _: &mut ()| {
            let theme = Theme::current(ui);
            for (name, variant) in [
                ("filled", TagVariant::Filled),
                ("solid", TagVariant::Solid),
                ("outlined", TagVariant::Outlined),
            ] {
                divider_with(
                    ui,
                    DividerOptions {
                        title: Some(&format!("Status ({name})")),
                        placement: egui::Align::Min,
                        ..Default::default()
                    },
                );
                ui.horizontal(|ui| {
                    for (label, icon, accent) in [
                        ("success", "check-circle", Some(&theme.success)),
                        ("processing", "sync", Some(&theme.info)),
                        ("warning", "exclamation-circle", Some(&theme.warning)),
                        ("error", "close-circle", Some(&theme.error)),
                        ("default", "clock-circle", None),
                    ] {
                        tag_with(
                            ui,
                            label,
                            TagOptions {
                                variant,
                                accent,
                                ..Default::default()
                            },
                            TagPresentation {
                                icon: Some(outlined(icon)),
                                spin_icon: label == "processing",
                                ..Default::default()
                            },
                        );
                    }
                });
            }
        },
        (),
    );
    assert_eq!(harness.query_all_by_label("processing").count(), 3);
    let initial = capture(&mut harness, "tag", "status");
    harness.run_steps(3);
    assert_ne!(harness.render().unwrap(), initial);
}

/// Reorder the rendered Tag row by dragging to a sibling with pointer input.
#[test]
fn official_tag_drag_reorder() {
    use egui_antd::tag_with;

    let mut harness = canvas(
        |ui, tags: &mut [usize; 3]| {
            let mut drop = None;
            ui.horizontal(|ui| {
                for (index, tag) in tags.iter().copied().enumerate() {
                    let id = egui::Id::unique(("tag drag", tag));
                    let response = ui
                        .dnd_drag_source(id, index, |ui| {
                            tag_with(
                                ui,
                                &format!("Tag {tag}"),
                                Default::default(),
                                TagPresentation::default(),
                            );
                        })
                        .response;
                    if let Some(from) = response.dnd_release_payload::<usize>() {
                        drop = Some((*from, index));
                    }
                }
            });
            if let Some((from, to)) = drop {
                if from < to {
                    tags[from..=to].rotate_left(1);
                } else if from > to {
                    tags[to..=from].rotate_right(1);
                }
            }
        },
        [1, 2, 3],
    );
    capture(&mut harness, "tag", "draggable");
    let start = harness.get_by_label("Tag 1").rect().center();
    let end = harness.get_by_label("Tag 3").rect().center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run_steps(2);
    harness.hover_at(end);
    harness.run_steps(4);
    harness.drop_at(end);
    harness.run_steps(5);
    assert_eq!(*harness.state(), [2, 3, 1]);
    capture(&mut harness, "tag", "draggable-reordered");
}

/// Keep an exit fade in the row and animate the new Tag after Enter.
#[test]
fn official_tag_add_remove() {
    use egui_antd::{Size, TagOptions, ThemeMetrics, tag_with};

    let mut harness = canvas(
        |ui,
         state: &mut (
            Vec<String>,
            Option<String>,
            bool,
            Option<(usize, String, f64)>,
            Option<(String, f64)>,
        )| {
            let now = ui.input(|input| input.time);
            let motion = ThemeMetrics::current(ui).motion;
            let mut removed = None;
            ui.horizontal(|ui| {
                for index in 0..=state.0.len() {
                    if let Some((position, label, started)) = &state.3
                        && index == *position
                    {
                        let progress = (1.0 - (now - started) / 0.2).clamp(0.0, 1.0) as f32;
                        if progress > 0.0 {
                            paint_exiting_tag(ui, label, progress);
                            ui.ctx().request_repaint();
                        }
                    }
                    let Some(label) = state.0.get(index) else {
                        continue;
                    };
                    let name = format!("Remove {label}");
                    let opacity = state
                        .4
                        .as_ref()
                        .filter(|(entering, _)| entering == label)
                        .map_or(1.0, |(_, started)| {
                            ((now - started) / 0.1).clamp(0.0, 1.0) as f32
                        });
                    let draw = |ui: &mut Ui| {
                        tag_with(
                            ui,
                            label,
                            TagOptions {
                                close_label: Some(&name),
                                ..Default::default()
                            },
                            TagPresentation::default(),
                        )
                    };
                    let clicked = if opacity < 1.0 {
                        ui.ctx().request_repaint();
                        ui.scope(|ui| {
                            ui.multiply_opacity(opacity);
                            draw(ui)
                        })
                        .inner
                    } else {
                        draw(ui)
                    };
                    if clicked {
                        removed = Some(index);
                    }
                }
            });
            if let Some(index) = removed {
                let tag = state.0.remove(index);
                state.3 = motion.then_some((index, tag, now));
            } else if state
                .3
                .as_ref()
                .is_some_and(|(_, _, started)| now - started >= 0.2)
            {
                state.3 = None;
            }
            let mut confirmed = false;
            if let Some(text) = &mut state.1 {
                let field = ui.add(Input::new(text).width(78.0).size(Size::Small));
                if std::mem::take(&mut state.2) {
                    field.request_focus();
                }
                confirmed = ui.input(|input| input.key_pressed(Key::Enter));
            } else if ui
                .add(
                    Button::new("New Tag")
                        .size(Size::Small)
                        .icon(outlined("plus"), IconPlacement::Start),
                )
                .clicked()
            {
                state.1 = Some(String::new());
                state.2 = true;
            }
            if confirmed
                && let Some(text) = state.1.take()
                && !text.is_empty()
                && !state.0.contains(&text)
            {
                state.4 = motion.then(|| (text.clone(), now));
                state.0.push(text);
            }
        },
        (
            ["Tag 1", "Tag 2", "Tag 3"].map(str::to_owned).to_vec(),
            None,
            false,
            None,
            None,
        ),
    );
    capture(&mut harness, "tag", "animation");
    harness.get_by_label("Remove Tag 1").click();
    harness.step();
    assert!(harness.state().3.is_some());
    let leaving = capture(&mut harness, "tag", "animation-leaving");
    harness.run_steps(5);
    assert_eq!(harness.state().0, ["Tag 2", "Tag 3"]);
    let removed = capture(&mut harness, "tag", "animation-removed");
    assert_ne!(
        leaving.view(16, 16, 215, 40).to_image(),
        removed.view(16, 16, 215, 40).to_image()
    );
    harness.get_by_label("New Tag").click();
    harness.run_steps(4);
    harness.get_by_role(Role::TextInput).type_text("Tag 4");
    harness.run_steps(3);
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert_eq!(harness.state().0, ["Tag 2", "Tag 3", "Tag 4"]);
    capture(&mut harness, "tag", "animation-added");
}

/// Shrink the exit clip with its remaining width while the presentation fades.
fn paint_exiting_tag(ui: &mut Ui, label: &str, remaining: f32) {
    let bounds = ui.available_rect_before_wrap();
    let font = egui::FontId::proportional(12.0);
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::BLACK)
        .size()
        .x;
    let occupied =
        egui::Rect::from_min_size(bounds.min, vec2((text_width + 29.0) * remaining, 22.0));
    let mut fading = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("exiting tag")
            .max_rect(bounds)
            .disabled(),
    );
    fading.set_opacity(remaining);
    fading.shrink_clip_rect(occupied);
    egui_antd::tag(&mut fading, label, None, true);
    ui.advance_cursor_after_rect(occupied);
}

/// Paint individually styled Tags and preserve selection within the two styled groups.
#[test]
fn official_tag_semantic_styles() {
    use egui_antd::{
        CheckableTagGroupStyle, CheckableTagOption, CheckableTagSelection, CheckableTagStyle,
        TagOptions, TagPresentation, TagVariant, checkable_tag_group_styled, tag_with,
    };

    let mut harness = canvas(
        |ui, checked: &mut (Option<usize>, Vec<usize>)| {
            ui.horizontal(|ui| {
                for (label, icon, variant, bg, text, ink) in [
                    (
                        "Object",
                        "check-circle",
                        TagVariant::Outlined,
                        [230, 247, 255],
                        [38, 38, 38],
                        [82, 196, 26],
                    ),
                    (
                        "Function",
                        "close-circle",
                        TagVariant::Filled,
                        [245, 239, 255],
                        [143, 135, 241],
                        [143, 135, 241],
                    ),
                ] {
                    let rgb = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
                    tag_with(
                        ui,
                        label,
                        TagOptions {
                            variant,
                            ..Default::default()
                        },
                        TagPresentation {
                            icon: Some(outlined(icon)),
                            background: Some(rgb(bg)),
                            text_color: Some(rgb(text)),
                            icon_color: Some(rgb(ink)),
                            ..Default::default()
                        },
                    );
                }
            });
            ui.add_space(16.0);
            for (index, labels) in [
                &["React", "Vue", "Angular"][..],
                &["meet-student", "thinkasany"],
            ]
            .into_iter()
            .enumerate()
            {
                let [red, green, blue] = if index == 0 {
                    [82, 196, 26]
                } else {
                    [143, 135, 241]
                };
                let with_alpha = |alpha| Color32::from_rgba_unmultiplied(red, green, blue, alpha);
                let choices = labels
                    .iter()
                    .enumerate()
                    .map(|(value, label)| CheckableTagOption { value, label })
                    .collect::<Vec<_>>();
                let selection = if index == 0 {
                    CheckableTagSelection::Single(&mut checked.0)
                } else {
                    CheckableTagSelection::Multiple(&mut checked.1)
                };
                checkable_tag_group_styled(
                    ui,
                    egui::Id::unique(("styled tags", index)),
                    &choices,
                    selection,
                    false,
                    CheckableTagGroupStyle {
                        background: Some(with_alpha(20)),
                        radius: 8,
                        padding: egui::Margin::symmetric(12, 8),
                        gap: Some(if index == 0 { 12.0 } else { 16.0 }),
                        item: CheckableTagStyle {
                            background: Some(with_alpha(26)),
                            text_color: Some(with_alpha(255)),
                            border: Some(Stroke::new(1.0, with_alpha(77))),
                            font_weight: (index == 1).then_some(500.0),
                        },
                    },
                );
                ui.add_space(8.0);
            }
        },
        (None, Vec::new()),
    );
    let frame = capture(&mut harness, "tag", "style-class");
    assert!(frame.pixels().any(|p| p.0 == [230, 247, 255, 255]));
    harness.get_by_label("React").click();
    harness.run_steps(4);
    assert_eq!(harness.state().0, Some(0));
    assert!(frame.pixels().any(|p| p.0 == [82, 196, 26, 255]));
    let selected = capture(&mut harness, "tag", "style-class-selected");
    assert!(selected.pixels().any(|p| p.0 == [82, 196, 26, 255]));
}

/// Draw the official photograph with and without the semantic thumbnail overrides.
#[test]
fn official_image_style_frame() {
    use egui_antd::{
        ImageOptions, ImagePreviewItem, ImagePreviewPresentation, ImageThumbnailStyle, image_with,
    };

    let mut harness = canvas(
        |ui, textures: &mut Option<(egui::TextureHandle, egui::TextureHandle)>| {
            let (color, muted) = textures.get_or_insert_with(|| styled_image_textures(ui.ctx()));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for (index, texture) in [&*color, &*muted].into_iter().enumerate() {
                    image_with(
                        ui,
                        egui::Id::unique(("styled image", index)),
                        ImagePreviewItem {
                            texture: texture.id(),
                            size: vec2(160.0, 157.0),
                            label: "Example image",
                        },
                        &mut false,
                        ImageOptions {
                            preview: false,
                            ..Default::default()
                        },
                        ImagePreviewPresentation {
                            thumbnail: ImageThumbnailStyle {
                                padding: 4,
                                radius: 8,
                                image_radius: 4,
                                border: if index == 1 {
                                    Stroke::new(2.0, Color32::from_rgb(165, 148, 249))
                                } else {
                                    Stroke::NONE
                                },
                            },
                            ..Default::default()
                        },
                    );
                }
            });
        },
        None,
    );
    let frame = capture(&mut harness, "image", "style-class");
    assert!(frame.pixels().any(|p| p.0 == [165, 148, 249, 255]));
    assert_eq!(
        harness
            .query_all_by_role_and_label(Role::Image, "Example image")
            .count(),
        2
    );
}

/// Load the same photograph twice and apply the example's grayscale filter to the second texture.
fn styled_image_textures(ctx: &egui::Context) -> (egui::TextureHandle, egui::TextureHandle) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/egui-antd/reference/antd-6.7.2/official-thumbnail.png");
    let Some(photo) = fs::read(path)
        .ok()
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
    else {
        return (
            image_fixture(ctx, [35, 119, 204]),
            image_fixture(ctx, [114, 132, 154]),
        );
    };
    let mut photo = photo.to_rgba8();
    let size = [photo.width() as usize, photo.height() as usize];
    let color = ctx.load_texture(
        "Official Image photograph",
        egui::ColorImage::from_rgba_unmultiplied(size, photo.as_raw()),
        egui::TextureOptions::LINEAR,
    );
    for pixel in photo.pixels_mut() {
        let [red, green, blue, _] = pixel.0.map(f32::from);
        let luminance = red * 0.2126 + green * 0.7152 + blue * 0.0722;
        for channel in &mut pixel.0[..3] {
            *channel = ((f32::from(*channel) + luminance) * 0.5).round() as u8;
        }
    }
    let muted = ctx.load_texture(
        "Official Image grayscale photograph",
        egui::ColorImage::from_rgba_unmultiplied(size, photo.as_raw()),
        egui::TextureOptions::LINEAR,
    );
    (color, muted)
}

/// Mount custom content in the actual fullscreen preview and receive pointer clicks.
#[test]
fn official_image_custom_render() {
    use egui_antd::{
        ImageOptions, ImagePreviewItem, ImagePreviewPresentation, ImageToolbarInfo, image_with,
    };

    let mut harness = canvas(
        |ui, state: &mut (Option<egui::TextureHandle>, bool, bool)| {
            let texture = state
                .0
                .get_or_insert_with(|| image_fixture(ui.ctx(), [35, 119, 204]));
            let mut render = |ui: &mut Ui, rect: egui::Rect, _: ImageToolbarInfo<'_>| {
                ui.painter().rect_filled(rect, 0, Color32::from_gray(16));
                let mut controls = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("media controls")
                        .max_rect(rect.shrink(12.0))
                        .layout(egui::Layout::bottom_up(egui::Align::Min)),
                );
                let caption = if state.2 {
                    "Pause preview"
                } else {
                    "Play preview"
                };
                if controls.add(Button::new(caption)).clicked() {
                    state.2 = !state.2;
                }
            };
            let mut no_toolbar = |_: &mut Ui, _: ImageToolbarInfo<'_>| None;
            image_with(
                ui,
                egui::Id::unique("custom preview"),
                ImagePreviewItem {
                    texture: texture.id(),
                    size: vec2(200.0, 160.0),
                    label: "basic image",
                },
                &mut state.1,
                ImageOptions::default(),
                ImagePreviewPresentation {
                    render_image: Some(&mut render),
                    toolbar: Some(&mut no_toolbar),
                    ..Default::default()
                },
            );
        },
        (None, false, false),
    );
    capture(&mut harness, "image", "imageRender");
    harness.get_by_label("basic image").click();
    harness.run_steps(8);
    capture(&mut harness, "image", "imageRender-open");
    harness.get_by_label("Play preview").click();
    harness.run_steps(5);
    assert!(harness.state().2);
    harness.get_by_label("Pause preview");
    harness.key_press(Key::Escape);
    harness.run_steps(8);
    assert!(!harness.state().1);
}

/// Exercise a real Image PreviewGroup within three independently controlled modal layers.
#[test]
fn official_image_nested_modals() {
    use egui_antd::{DialogOptions, ImagePreviewItem, image_preview_group, modal_with};

    let mut harness = canvas(
        |ui,
         state: &mut (
            Option<[egui::TextureHandle; 2]>,
            [bool; 3],
            Option<usize>,
            bool,
        )| {
            let textures = state.0.get_or_insert_with(|| {
                ["official-ant-logo.svg", "official-image-method-draw.svg"].map(|name| {
                    official_svg_texture(ui.ctx(), name)
                        .unwrap_or_else(|| image_fixture(ui.ctx(), [35, 119, 204]))
                })
            });
            let [first, second, third] = &mut state.1;
            *first |= ui.add(Button::new("showModal")).clicked();
            let options = DialogOptions {
                modal_motion: false,
                ..Default::default()
            };
            modal_with(
                ui.ctx(),
                egui::Id::unique("image modal 1"),
                first,
                "",
                options,
                |ui| {
                    *second |= ui.add(Button::new("test2")).clicked();
                    modal_with(
                        ui.ctx(),
                        egui::Id::unique("image modal 2"),
                        second,
                        "",
                        options,
                        |ui| {
                            *third |= ui.add(Button::new("test3")).clicked();
                            modal_with(
                                ui.ctx(),
                                egui::Id::unique("image modal 3"),
                                third,
                                "",
                                options,
                                |ui| {
                                    let items =
                                        std::array::from_fn::<_, 2, _>(|index| ImagePreviewItem {
                                            texture: textures[index].id(),
                                            size: vec2(
                                                200.0,
                                                if index == 0 { 200.0 } else { 192.0 },
                                            ),
                                            label: ["svg image", "second image"][index],
                                        });
                                    egui_antd::image_with(
                                        ui,
                                        egui::Id::unique("standalone nested image"),
                                        ImagePreviewItem {
                                            label: "Standalone SVG",
                                            ..items[0]
                                        },
                                        &mut state.3,
                                        Default::default(),
                                        egui_antd::ImagePreviewPresentation::default(),
                                    );
                                    egui_antd::divider(ui, None);
                                    image_preview_group(
                                        ui,
                                        egui::Id::unique("nested images"),
                                        &items,
                                        &mut state.2,
                                    );
                                },
                                None,
                            );
                        },
                        None,
                    );
                },
                None,
            );
        },
        (None, [false; 3], None, false),
    );
    capture(&mut harness, "image", "nested");
    for label in ["showModal", "test2", "test3", "svg image"] {
        harness.get_by_label(label).click();
        harness.run_steps(8);
    }
    assert_eq!(harness.state().1, [true; 3]);
    assert_eq!(harness.state().2, Some(0));
    capture(&mut harness, "image", "nested-preview");
    harness.key_press(Key::ArrowRight);
    harness.run_steps(4);
    assert_eq!(harness.state().2, Some(1));
    harness.key_press(Key::Escape);
    harness.run_steps(8);
    assert_eq!(harness.state().1, [true; 3]);
    assert_eq!(harness.state().2, None);
}

/// Rasterize a locally cached Ant Design example SVG at its natural size.
fn official_svg_texture(ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/egui-antd/reference/antd-6.7.2");
    let bytes = fs::read(root.join(name)).ok()?;
    let tree = resvg::usvg::Tree::from_data(&bytes, &Default::default()).ok()?;
    let size = tree.size().to_int_size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let image = egui::ColorImage::from_rgba_premultiplied(
        [size.width() as usize, size.height() as usize],
        pixmap.data(),
    );
    Some(ctx.load_texture(name, image, egui::TextureOptions::LINEAR))
}

/// Produce a colored 400-by-300 texture with a position-dependent light stripe for pixel checks.
fn image_fixture(ctx: &egui::Context, [r, g, b]: [u8; 3]) -> egui::TextureHandle {
    let mut image = egui::ColorImage::filled([400, 300], Color32::from_rgb(r, g, b));
    for y in 0_usize..300 {
        for x in 0_usize..400 {
            if x.abs_diff(y) < 35 {
                image[(x, y)] = Color32::from_rgb(242, 234, 204);
            }
        }
    }
    ctx.load_texture(
        "original Image fixture",
        image,
        egui::TextureOptions::LINEAR,
    )
}

/// Look up an outlined icon. Example: plus decorates the Larger button.
fn outlined(name: &str) -> OfficialIcon {
    OfficialIcon::find(name, IconStyle::Outlined).unwrap()
}

/// Paint an Ant logo centered in a high-correction QR code.
fn ant_icon(size: f32) -> QrCodeIcon {
    QrCodeIcon {
        icon: outlined("ant-design"),
        size,
        color: Some(Color32::from_rgb(22, 119, 255)),
    }
}

/// Set the CDP viewport geometry for the native capture.
fn canvas<State: 'static>(
    mut draw: impl FnMut(&mut Ui, &mut State) + 'static,
    state: State,
) -> Harness<'static, State> {
    let mut harness = Harness::builder()
        .with_size([900.0, 660.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.1)
        .build_ui_state(
            move |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(8.0);
                ConfigProvider::new(Theme::LIGHT).show(ui, |ui| {
                    let bounds = ui
                        .available_rect_before_wrap()
                        .with_min_x(16.0)
                        .with_max_x(884.0);
                    let mut canvas = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                    draw(&mut canvas, state);
                });
            },
            state,
        );
    harness.run_steps(4);
    harness
}

/// Store a genuine rendered frame under the requested screenshot root.
fn capture<State>(
    harness: &mut Harness<'_, State>,
    component: &str,
    stem: &str,
) -> image::RgbaImage {
    let frame = harness.render().unwrap();
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join(component);
        fs::create_dir_all(&folder).unwrap();
        frame
            .save(folder.join(format!("official-{stem}.png")))
            .unwrap();
    }
    frame
}

use image::GenericImageView as _;
