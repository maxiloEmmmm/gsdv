use super::*;

const RED: Color = Color::Rgb(1.0, 0.0, 0.0);

#[test]
fn dvips_color_specials_parse() {
    assert_eq!(
        color_special("color push rgb 1 0 0"),
        Some(ColorSpecial::Push(Some(RED)))
    );
    assert_eq!(color_special("color pop"), Some(ColorSpecial::Pop));
    assert_eq!(
        color_special("color push  gray .5"),
        Some(ColorSpecial::Push(Some(Color::Gray(0.5))))
    );
    // Yellow in CMYK, as \colorbox{yellow} sends it.
    assert_eq!(
        color_special("color push cmyk 0 0 1 0"),
        Some(ColorSpecial::Push(Some(Color::Cmyk(0.0, 0.0, 1.0, 0.0))))
    );
    assert_eq!(
        color_special("color push hsb 0 1 1"),
        Some(ColorSpecial::Push(Some(RED)))
    );
    assert_eq!(
        color_special("color rgb 1 0 0"),
        Some(ColorSpecial::Set(Some(RED)))
    );
}

#[test]
fn unknown_colors_and_other_specials() {
    // A dvips colour name keeps the current colour (the pop still matches).
    assert_eq!(
        color_special("color push  Black"),
        Some(ColorSpecial::Push(None))
    );
    assert_eq!(
        color_special("color push rgb 1 0"),
        Some(ColorSpecial::Push(None))
    );
    assert_eq!(color_special("background rgb 1 1 1"), None);
    assert_eq!(color_special("gsdv1:pdf 0 g"), None);
    assert_eq!(color_special("colorful"), None);
}
