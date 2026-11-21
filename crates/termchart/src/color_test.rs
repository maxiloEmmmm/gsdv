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
