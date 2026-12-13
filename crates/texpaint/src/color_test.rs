use super::*;

const RED: Rgb = Rgb {
    r: 1.0,
    g: 0.0,
    b: 0.0,
};

#[test]
fn dvips_color_specials_parse() {
    assert_eq!(
        color_op("color push rgb 1 0 0"),
        Some(ColorOp::Push(Some(RED)))
    );
    assert_eq!(color_op("color pop"), Some(ColorOp::Pop));
    assert_eq!(
        color_op("color push  gray 0.5"),
        Some(ColorOp::Push(Some(Rgb {
            r: 0.5,
            g: 0.5,
            b: 0.5
        })))
    );
    // Yellow in CMYK, as \colorbox{yellow} sends it.
    assert_eq!(
        color_op("color push cmyk 0 0 1 0"),
        Some(ColorOp::Push(Some(Rgb {
            r: 1.0,
            g: 1.0,
            b: 0.0
        })))
    );
    assert_eq!(
        color_op("color push hsb 0 1 1"),
        Some(ColorOp::Push(Some(RED)))
    );
    assert_eq!(color_op("color rgb 1 0 0"), Some(ColorOp::Set(Some(RED))));
}

#[test]
fn unknown_colors_and_other_specials() {
    // A dvips colour name keeps the current colour (the pop still matches).
    assert_eq!(color_op("color push  Black"), Some(ColorOp::Push(None)));
    assert_eq!(color_op("color push rgb 1 0"), Some(ColorOp::Push(None)));
    assert_eq!(color_op("background rgb 1 1 1"), None);
    assert_eq!(color_op("pdf:code 0 g"), None);
    assert_eq!(color_op("colorful"), None);
}
