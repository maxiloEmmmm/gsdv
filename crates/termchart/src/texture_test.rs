use super::*;
use crate::opt;

const BOX: (f64, f64, f64, f64) = (0.0, 0.0, 100.0, 100.0);
const PIXEL: (f64, f64) = (4.0, 4.0);

fn color_at(t: &Texture, x: f64, y: f64) -> Rgb {
    t.sample(x, y, BOX, PIXEL).expect("sample").color
}

#[test]
fn linear_gradient_angle_follows_g_convention() {
    // G：0° 从左到右，90° 从上到下，270° 从下到上（面积图常用：顶部主色、底部白）。
    let t = Texture::parse("l(270) 0:#ffffff 1:#1890ff").unwrap();
    assert_eq!(color_at(&t, 50.0, 100.0), Rgb(255, 255, 255));
    assert_eq!(color_at(&t, 50.0, 0.0), Rgb(0x18, 0x90, 0xff));
    let t = Texture::parse("l(0) 0:#000000 1:#ffffff").unwrap();
    assert_eq!(color_at(&t, 0.0, 50.0), Rgb(0, 0, 0));
    let mid = color_at(&t, 50.0, 50.0);
    assert!((120..=135).contains(&mid.0), "中点约为灰色：{mid:?}");
}

#[test]
fn gradient_stops_keep_alpha_and_order() {
    let t = Texture::parse("l(0) 1:rgba(255, 0, 0, 0.5) 0:#0000ff").unwrap();
    let Texture::Linear { stops, .. } = &t else {
        panic!("线性渐变");
    };
    assert_eq!(stops[0].color, Rgb(0, 0, 255));
    assert_eq!(stops[1].color, Rgb(255, 0, 0));
    assert!((stops[1].alpha - 0.5).abs() < 1e-9);
    assert!(t.translucent());
}

#[test]
fn css_linear_gradient_uses_g_angle_and_spaces_stops() {
    // G 直接把 CSS 角度当作自己的角度：-90deg 从下到上。
    let t = Texture::parse("linear-gradient(-90deg, white 0%, darkgreen 100%)").unwrap();
    assert_eq!(color_at(&t, 50.0, 100.0), Rgb(255, 255, 255));
    let t = Texture::parse("linear-gradient(90deg, #000, #888, #fff)").unwrap();
    let Texture::Linear { stops, angle } = &t else {
        panic!("线性渐变");
    };
    assert_eq!(*angle, 90.0);
    assert_eq!(
        stops.iter().map(|s| s.offset).collect::<Vec<_>>(),
        vec![0.0, 0.5, 1.0]
    );
}

#[test]
fn css_linear_gradient_directions_follow_g_side_or_corner_map() {
    let angle = |s: &str| match Texture::parse(s) {
        Some(Texture::Linear { angle, .. }) => angle,
        other => panic!("{s}: {other:?}"),
    };
    // 不写方向：G 用 0°（从左到右），不是 CSS 的 `to bottom`。
    assert_eq!(angle("linear-gradient(#000, #fff)"), 0.0);
    assert_eq!(angle("linear-gradient(to right, #000, #fff)"), 0.0);
    assert_eq!(angle("linear-gradient(to bottom, #000, #fff)"), 90.0);
    assert_eq!(angle("linear-gradient(to left, #000, #fff)"), 180.0);
    assert_eq!(angle("linear-gradient(to top, #000, #fff)"), -90.0);
    // 斜角：两词顺序随意。
    assert_eq!(angle("linear-gradient(to right bottom, #000, #fff)"), 45.0);
    assert_eq!(angle("linear-gradient(to bottom  right, #000, #fff)"), 45.0);
    assert_eq!(angle("linear-gradient(to left bottom, #000, #fff)"), 135.0);
    assert_eq!(angle("linear-gradient(to top left, #000, #fff)"), 225.0);
    assert_eq!(angle("linear-gradient(to right top, #000, #fff)"), -45.0);
    // 不认识的方位：G 的 `|| 0`。
    assert_eq!(angle("linear-gradient(to middle, #000, #fff)"), 0.0);
    // 方向角 225：起点（黑）在右下，终点（白）在左上。
    let t = Texture::parse("linear-gradient(to left top, #000, #fff)").unwrap();
    assert_eq!(color_at(&t, 0.0, 0.0), Rgb(255, 255, 255));
    assert_eq!(color_at(&t, 100.0, 100.0), Rgb(0, 0, 0));
}

#[test]
fn legacy_radial_gradient_is_centred_and_reaches_the_corners() {
    // G 的 `r(x, y, r)` 忽略参数：圆心在中央，半径到最远的角。
    let t = Texture::parse("r(0.5, 0.5, 0.1) 0:#ffffff 1:#000000").unwrap();
    assert_eq!(color_at(&t, 50.0, 50.0), Rgb(255, 255, 255));
    assert_eq!(color_at(&t, 0.0, 0.0), Rgb(0, 0, 0));
}

#[test]
fn gauge_gradient_with_colon_after_angle_parses() {
    let t = Texture::parse("l(0):0:#37b38e 1:#D9C652").unwrap();
    assert_eq!(t.representative(), Some(Rgb(0xd9, 0xc6, 0x52)));
}

#[test]
fn plain_colours_are_not_textures() {
    assert!(Texture::parse("#ff0000").is_none());
    assert!(Texture::parse("red").is_none());
}

#[test]
fn dots_pattern_follows_g_pattern_unit_and_stagger() {
    // size 6 + padding 2，交错 → 16px 的单元，点在 (4, 4) 与 (12, 12)。
    let p = Pattern::from_opt(&opt! {"image" => opt!{
        "type" => "dots", "size" => 6.0, "padding" => 2.0,
        "fill" => "#ff0000", "backgroundColor" => "#000000"
    }})
    .unwrap();
    assert_eq!((p.width, p.height), (16.0, 16.0));
    let fg = p.sample(4.0, 4.0, (1.0, 1.0)).unwrap();
    assert!(fg.foreground && fg.color == Rgb(255, 0, 0));
    let bg = p.sample(12.0, 4.0, (1.0, 1.0)).unwrap();
    assert!(!bg.foreground && bg.color == Rgb(0, 0, 0));
    // 重复：下一个单元同样有点。
    assert!(p.sample(20.0, 20.0, (1.0, 1.0)).unwrap().foreground);
}

#[test]
fn pattern_rotation_turns_lines_diagonal() {
    let lines = |deg: f64| {
        Pattern::from_opt(&opt! {
            "image" => opt!{"type" => "lines", "stroke" => "#fff", "lineWidth" => 2.0, "spacing" => 6.0},
            "transform" => format!("rotate({deg}deg)")
        })
        .unwrap()
    };
    // 不旋转：横线在 y = 0（单元高 8px），同一行上处处是线。
    let flat = lines(0.0);
    assert!((0..8).all(|i| flat.sample(f64::from(i) * 4.0, 0.0, (1.0, 1.0)).is_some()));
    assert!(flat.sample(0.0, 4.0, (1.0, 1.0)).is_none());
    // 旋转 90°：变成竖线。
    let turned = lines(90.0);
    assert!(turned.sample(0.0, 4.0, (1.0, 1.0)).is_some());
    assert!(turned.sample(4.0, 0.0, (1.0, 1.0)).is_none());
}

#[test]
fn g_element_tree_pattern_uses_root_rect_as_unit() {
    let p = Pattern::from_opt(&opt! {"image" => opt!{
        "type" => "rect",
        "style" => opt!{"width" => 10.0, "height" => 10.0, "fill" => "#edaa53"},
        "children" => vec![opt!{"type" => "path", "style" => opt!{"d" => "M 0 0 L 10 10", "stroke" => "#44120c", "lineWidth" => 1.0}}]
    }})
    .unwrap();
    assert_eq!((p.width, p.height), (10.0, 10.0));
    let on = p.sample(5.0, 5.0, (1.0, 1.0)).unwrap();
    assert!(on.foreground && on.color == Rgb(0x44, 0x12, 0x0c));
    let off = p.sample(8.0, 2.0, (1.0, 1.0)).unwrap();
    assert!(!off.foreground && off.color == Rgb(0xed, 0xaa, 0x53));
}

#[test]
fn thin_pattern_lines_cover_at_least_one_subpixel() {
    // 0.5px 的线在 4px 的子像素上按半个子像素算，不会整条消失。
    let p = Pattern::from_opt(&opt! {"image" => opt!{
        "type" => "lines", "stroke" => "#fff", "lineWidth" => 0.5, "spacing" => 10.0
    }})
    .unwrap();
    assert!(p.sample(3.0, 1.9, (4.0, 4.0)).is_some());
}

#[test]
fn pattern_finer_than_two_subpixels_becomes_its_average_tone() {
    // 4px 的交叉线（custom-pattern）在 4px 的子像素上只剩摩尔纹：整块按平均色画，
    // 疏密不同的图案是深浅不同的颜色。
    let tile = |size: f64| {
        Pattern::from_opt(&opt! {"image" => opt!{
            "type" => "rect",
            "style" => opt!{"width" => size, "height" => size, "fill" => "#edaa53"},
            "children" => vec![opt!{"type" => "path", "style" => opt!{
                "d" => format!("M 0 0 L {size} {size} M 0 {size} L {size} 0"),
                "stroke" => "#44120c", "lineWidth" => 1.0}}]
        }})
        .unwrap()
    };
    let dense = tile(4.24);
    let samples: Vec<Sample> = (0..12)
        .map(|i| {
            dense
                .sample(f64::from(i) * 1.7, f64::from(i) * 2.3, (4.0, 4.0))
                .unwrap()
        })
        .collect();
    assert!(samples.iter().all(|s| s == &samples[0] && !s.foreground));
    let sparse = tile(7.07).sample(1.0, 1.0, (4.0, 4.0)).unwrap();
    assert!(samples[0].color.luminance() < sparse.color.luminance());
    // 子像素更细（1px）时照常画图案。
    let on = dense.sample(2.12, 2.12, (1.0, 1.0)).unwrap();
    assert!(on.foreground);
}

#[test]
fn image_pattern_parses_legacy_p_syntax() {
    let t = Texture::parse("p(a)https://example.com/tile.png").unwrap();
    assert_eq!(t.image_sources(), ["https://example.com/tile.png"]);
    let Texture::Pattern(p) = &t else {
        panic!("pattern")
    };
    assert!(p.repeat_x && p.repeat_y);
    let Texture::Pattern(p) = Texture::parse("p(n)tile.png").unwrap() else {
        panic!("pattern")
    };
    assert!(!p.repeat_x && !p.repeat_y);
    // 图片没提供时绘制按普通颜色。
    assert!(Texture::with_images(&Arc::new(t), None).is_none());
}
