use super::*;

#[test]
fn parses_hex_rgb_functions_and_names() {
    assert_eq!(Rgb::parse("#2563EB"), Some(Rgb(0x25, 0x63, 0xeb)));
    assert_eq!(Rgb::parse("#fff"), Some(Rgb(255, 255, 255)));
    assert_eq!(Rgb::parse("#11223344"), Some(Rgb(0x11, 0x22, 0x33)));
    assert_eq!(Rgb::parse("rgb(1, 2, 300)"), Some(Rgb(1, 2, 255)));
    assert_eq!(Rgb::parse("rgba(10,20,30,0.5)"), Some(Rgb(10, 20, 30)));
    assert_eq!(Rgb::parse("SteelBlue"), Some(Rgb(70, 130, 180)));
    assert_eq!(Rgb::parse("#12"), None);
    assert_eq!(Rgb::parse("nope"), None);
}

#[test]
fn contrast_matches_wcag_extremes() {
    let c = Rgb(0, 0, 0).contrast(Rgb(255, 255, 255));
    assert!((c - 21.0).abs() < 0.01, "{c}");
    assert!((Rgb(10, 10, 10).contrast(Rgb(10, 10, 10)) - 1.0).abs() < 1e-9);
}

#[test]
fn quantize_picks_cube_or_gray_and_16_color() {
    assert_eq!(
        ColorDepth::Ansi256.quantize(Rgb(255, 0, 0)),
        Some(TermColor::Indexed(196))
    );
    assert_eq!(
        ColorDepth::Ansi256.quantize(Rgb(128, 128, 128)),
        Some(TermColor::Indexed(244))
    );
    assert_eq!(
        ColorDepth::Ansi16.quantize(Rgb(250, 5, 5)),
        Some(TermColor::Indexed(9))
    );
    assert_eq!(ColorDepth::Mono.quantize(Rgb(1, 2, 3)), None);
}

#[test]
fn ramp_interpolates_between_stops() {
    let ramp = Ramp::new(vec![Rgb(0, 0, 0), Rgb(200, 100, 0)]);
    assert_eq!(ramp.at(0.5), Rgb(100, 50, 0));
    assert_eq!(ramp.at(2.0), Rgb(200, 100, 0));
    assert_eq!(
        ramp.sample(3),
        vec![Rgb(0, 0, 0), Rgb(100, 50, 0), Rgb(200, 100, 0)]
    );
}

#[test]
fn parses_every_css_named_color() {
    assert_eq!(Rgb::parse("skyblue"), Some(Rgb(135, 206, 235)));
    assert_eq!(Rgb::parse("DeepSkyBlue"), Some(Rgb(0, 191, 255)));
    assert_eq!(Rgb::parse("lightsteelblue"), Some(Rgb(176, 196, 222)));
    assert_eq!(Rgb::parse("darkgreen"), Some(Rgb(0, 100, 0)));
    assert_eq!(Rgb::parse("rebeccapurple"), Some(Rgb(102, 51, 153)));
    assert_eq!(Rgb::parse("yellowgreen"), Some(Rgb(154, 205, 50)));
    assert_eq!(Rgb::parse("aliceblue"), Some(Rgb(240, 248, 255)));
    assert_eq!(Rgb::parse("notacolor"), None);
}

#[test]
fn paint_strings_resolve_gradients_and_alpha() {
    assert_eq!(
        Rgb::parse_paint("l(270) 0:#ffffff 0.5:#7ec2f3 1:#1890ff"),
        Some(Rgb(0x18, 0x90, 0xff))
    );
    assert_eq!(
        Rgb::parse_paint("linear-gradient(-90deg, white 0%, darkgreen 100%)"),
        Some(Rgb(0, 100, 0))
    );
    assert_eq!(Rgb::parse_paint("not a colour"), None);
    assert_eq!(Rgb::parse_alpha("rgba(0, 0, 0, 0.25)"), Some(0.25));
    assert_eq!(Rgb::parse_alpha("#ff000080"), Some(128.0 / 255.0));
    assert_eq!(Rgb::parse_alpha("#ff0000"), None);
}

#[test]
fn lab_hcl_hsl_and_cubehelix_round_trip() {
    for c in [
        Rgb(37, 99, 235),
        Rgb(250, 200, 10),
        Rgb(128, 128, 128),
        Rgb(0, 0, 0),
    ] {
        let (l, a, b) = c.to_lab();
        assert!(Rgb::from_lab(l, a, b).distance2(c) <= 3, "{c:?}");
        let (h, ch, l) = c.to_hcl();
        assert!(Rgb::from_hcl(h, ch, l).distance2(c) <= 3, "{c:?}");
        let (h, s, l) = c.to_cubehelix();
        assert!(Rgb::from_cubehelix(h, s, l).distance2(c) <= 3, "{c:?}");
        let (h, s, l) = c.to_hsl();
        assert!(
            Rgb::from_hsl(if h.is_nan() { 0.0 } else { h }, s, l).distance2(c) <= 3,
            "{c:?}"
        );
    }
    assert_eq!(Interp::parse("interpolateHcl"), Some(Interp::Hcl));
    assert_eq!(Interp::parse("hsl-long"), Some(Interp::HslLong));
}

#[test]
fn legible_on_keeps_hue_and_reaches_contrast() {
    let dark = Rgb(20, 20, 20);
    let navy = Rgb(20, 30, 90);
    let out = navy.legible_on(dark, 3.0);
    assert!(out.contrast(dark) >= 3.0, "{out:?}");
    let (h0, _, _) = navy.to_hsl();
    let (h1, _, _) = out.to_hsl();
    assert!((h0 - h1).abs() < 3.0, "{h0} {h1}");
    // 已经够的颜色不动；浅色底上把浅色调暗。
    assert_eq!(Rgb(255, 200, 0).legible_on(dark, 3.0), Rgb(255, 200, 0));
    let white = Rgb(255, 255, 255);
    assert!(Rgb(250, 240, 120).legible_on(white, 3.0).contrast(white) >= 3.0);
    // 黑色在深色底上变成灰色。
    let black = Rgb(0, 0, 0).legible_on(dark, 3.0);
    assert!(black.contrast(dark) >= 3.0 && black.0 == black.1 && black.1 == black.2);
}

#[test]
fn unknown_backdrop_keeps_opacity_levels_apart() {
    let blue = Rgb(23, 131, 255);
    let levels: Vec<(Rgb, bool)> = [1.0, 0.9, 0.7, 0.5, 0.3, 0.1]
        .iter()
        .map(|&a| blue.unknown_backdrop(a))
        .collect();
    for (i, a) in levels.iter().enumerate() {
        for b in &levels[i + 1..] {
            assert_ne!(a, b);
        }
    }
    assert!(!levels[1].1 && levels[2].1);
    // 灰色没有彩度可褪，仍然分得开（同色半透明叠加：0.4 与叠了两层的 0.64）。
    let grey = Rgb(170, 170, 170);
    assert_ne!(grey.unknown_backdrop(0.4), grey.unknown_backdrop(0.64));
}

#[test]
fn unknown_backdrop_keeps_the_hue_of_faint_fills() {
    // quadrant-scatter：浅绿与米色、不透明度 0.2。背景未知时只压暗、补回饱和度，色相分得开，
    // 半亮度的整格底色（dim_bg）之后也一样。
    let (green, beige) = (Rgb(0xa3, 0xdd, 0xa1), Rgb(0xd8, 0xd0, 0xc0));
    let seen = |c: Rgb| crate::raster::dim_bg(c.unknown_backdrop(0.2).0);
    let (g, b) = (seen(green).to_hsl(), seen(beige).to_hsl());
    let dh = (g.0 - b.0).abs().min(360.0 - (g.0 - b.0).abs());
    assert!(dh > 60.0, "{g:?} {b:?}");
    assert!(g.1 > 0.25, "绿色仍有彩度：{g:?}");
    // 不透明度不同仍然深浅不同。
    assert!(green.unknown_backdrop(0.2).0.luminance() < green.unknown_backdrop(0.6).0.luminance());
}
