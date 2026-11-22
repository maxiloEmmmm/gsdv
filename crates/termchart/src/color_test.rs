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
