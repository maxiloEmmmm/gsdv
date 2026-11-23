use super::*;

const RED: Rgb = Rgb(255, 0, 0);
const BLUE: Rgb = Rgb(0, 0, 255);

fn paint(color: Rgb, priority: u16, element: u32) -> Paint {
    Paint::opaque(color, priority, element)
}

fn render(canvas: &Canvas, w: u16, h: u16) -> Raster {
    let mut raster = Raster::new(w, h);
    canvas.composite(&mut raster, 0, 0);
    raster
}

#[test]
fn huge_off_canvas_rects_and_lines_finish_quickly() {
    let started = std::time::Instant::now();
    let mut c = Canvas::new(Resolution::Braille, 10, 5);
    c.set_paint(paint(RED, 0, 1));
    c.fill_rect(0.0, 0.0, 1e300, 1e300);
    c.fill_rect(-1e300, -1e300, 1e300, 1e300);
    c.fill_rect(0.0, 1e300, 5.0, -1e18);
    c.line(-1e300, 2.0, 1e300, 2.5);
    c.line(-1e18, -1e18, 1e18, 1e18);
    c.line(1e17, 1.0, 2e17, 1.0);
    c.set_rough(1.0);
    c.line(-1e18, -1e18, 1e18, 1e18);
    let raster = render(&c, 10, 5);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(raster.to_plain().contains('⣿'));
}

#[test]
fn clipped_line_keeps_the_visible_part() {
    let mut a = Canvas::new(Resolution::Braille, 10, 5);
    a.set_paint(paint(RED, 0, 1));
    a.line(-1e9, 2.0, 1e9, 2.0);
    let mut b = Canvas::new(Resolution::Braille, 10, 5);
    b.set_paint(paint(RED, 0, 1));
    b.line(0.0, 2.0, 10.0, 2.0);
    assert_eq!(render(&a, 10, 5).to_plain(), render(&b, 10, 5).to_plain());
}

#[test]
fn braille_line_sets_dots_and_hits() {
    let mut c = Canvas::new(Resolution::Braille, 2, 1);
    c.set_paint(paint(RED, 0, 3));
    c.line(0.0, 0.1, 1.99, 0.9);
    let r = render(&c, 2, 1);
    let text = r.row_text(0);
    assert!(
        text.chars()
            .all(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch)),
        "{text}"
    );
    assert_eq!(r.cell(0, 0).fg, Some(RED));
    assert_eq!(r.hit(0, 0), Some(3));
}

#[test]
fn higher_priority_wins_shared_braille_cell() {
    let mut c = Canvas::new(Resolution::Braille, 1, 1);
    c.set_paint(paint(RED, 5, 1));
    c.plot(0, 0);
    c.set_paint(paint(BLUE, 1, 2));
    c.plot(1, 3);
    c.plot(1, 2);
    let r = render(&c, 1, 1);
    assert_eq!(r.cell(0, 0).fg, Some(RED), "高优先级的颜色胜出");
    assert_eq!(r.cell(0, 0).ch, '\u{28a1}', "所有点仍然显示");
}

#[test]
fn halfblock_uses_two_colors() {
    let mut c = Canvas::new(Resolution::HalfBlock, 3, 1);
    c.set_paint(paint(RED, 0, 0));
    c.fill_rect(0.0, 0.0, 2.0, 0.5);
    c.set_paint(paint(BLUE, 0, 1));
    c.fill_rect(1.0, 0.5, 3.0, 1.0);
    let r = render(&c, 3, 1);
    assert_eq!(r.row_text(0), "▀▀▄");
    assert_eq!((r.cell(1, 0).fg, r.cell(1, 0).bg), (Some(RED), Some(BLUE)));
}

#[test]
fn eighths_vertical_bars_show_fractions() {
    // 一列 3 格高，柱高 1.375 格 = 底下 1 格满 + 3/8。
    let mut c = Canvas::new(Resolution::EighthsV, 1, 3);
    c.set_paint(paint(RED, 0, 0));
    c.fill_rect(0.0, 3.0 - 1.375, 1.0, 3.0);
    let r = render(&c, 1, 3);
    assert_eq!(r.to_plain(), "\n▃\n█\n");
}

#[test]
fn eighths_stacked_segments_share_a_cell() {
    let mut c = Canvas::new(Resolution::EighthsV, 1, 1);
    c.set_paint(paint(RED, 0, 0));
    c.fill_rect(0.0, 0.5, 1.0, 1.0);
    c.set_paint(paint(BLUE, 0, 1));
    c.fill_rect(0.0, 0.0, 1.0, 0.5);
    let r = render(&c, 1, 1);
    assert_eq!(r.cell(0, 0).ch, '▄');
    assert_eq!((r.cell(0, 0).fg, r.cell(0, 0).bg), (Some(RED), Some(BLUE)));
}

#[test]
fn eighths_top_aligned_uses_reverse_without_background() {
    let mut c = Canvas::new(Resolution::EighthsV, 1, 1);
    c.set_paint(paint(RED, 0, 0));
    c.fill_rect(0.0, 0.0, 1.0, 0.25);
    let r = render(&c, 1, 1);
    let cell = r.cell(0, 0);
    assert_eq!(cell.ch, '▆');
    assert_eq!(cell.attrs & attr::REVERSE, attr::REVERSE);
    assert_eq!(cell.fg, Some(RED));
}

#[test]
fn eighths_horizontal_bars() {
    let mut c = Canvas::new(Resolution::EighthsH, 3, 1);
    c.set_paint(paint(BLUE, 0, 0));
    c.fill_rect(0.0, 0.0, 2.5, 1.0);
    let r = render(&c, 3, 1);
    assert_eq!(r.to_plain(), "██▌\n");
}

#[test]
fn polygon_fill_covers_triangle() {
    let mut c = Canvas::new(Resolution::Quadrant, 4, 2);
    c.set_paint(paint(RED, 0, 0));
    c.fill_polygon(&[(0.0, 2.0), (4.0, 2.0), (4.0, 0.0)]);
    let r = render(&c, 4, 2);
    assert_eq!(r.cell(3, 1).ch, '█');
    assert_eq!(r.cell(0, 0).ch, ' ');
}

#[test]
fn sextant_chars_skip_half_blocks() {
    assert_eq!(sextant_char(1), '\u{1FB00}');
    assert_eq!(sextant_char(21), '▌');
    assert_eq!(sextant_char(22), '\u{1FB14}');
    assert_eq!(sextant_char(62), '\u{1FB3B}');
}

const GREEN: Rgb = Rgb(0, 200, 0);

#[test]
fn translucent_fill_blends_with_lower_layer_in_cell() {
    let mut raster = Raster::new(1, 1);
    raster.put(0, 0, '█', Style::fg(BLUE));
    let mut c = Canvas::new(Resolution::Quadrant, 1, 1);
    c.set_paint(paint(RED, 0, 1).with_opacity(0.5));
    c.fill_rect(0.0, 0.0, 1.0, 1.0);
    c.composite(&mut raster, 0, 0);
    let cell = raster.cell(0, 0);
    assert_eq!(
        cell.fg,
        Some(BLUE.lerp(RED, 128.0 / 255.0)),
        "与下层颜色混合"
    );
    assert_eq!(cell.attrs & attr::DIM, 0);
}

#[test]
fn translucent_fill_blends_with_known_background() {
    let mut raster = Raster::new(1, 1);
    raster.reset(1, 1, Some(Rgb(255, 255, 255)));
    let mut c = Canvas::new(Resolution::HalfBlock, 1, 1);
    c.set_paint(paint(BLUE, 0, 1).with_opacity(0.2));
    c.fill_rect(0.0, 0.0, 1.0, 1.0);
    c.composite(&mut raster, 0, 0);
    let fg = raster.cell(0, 0).fg.unwrap();
    assert!(fg.0 > 150 && fg.2 == 255, "浅色背景上变淡：{fg}");
}

#[test]
fn translucent_fill_without_background_uses_dim() {
    let mut c = Canvas::new(Resolution::HalfBlock, 1, 1);
    c.set_paint(paint(RED, 0, 1).with_opacity(0.3));
    c.fill_rect(0.0, 0.0, 1.0, 1.0);
    let r = render(&c, 1, 1);
    assert_eq!(
        r.cell(0, 0).fg,
        Some(RED.unknown_backdrop(f64::from(alpha_u8(0.3)) / 255.0).0)
    );
    assert_ne!(
        r.cell(0, 0).attrs & attr::DIM,
        0,
        "背景未知时退化为弱化属性"
    );
}

#[test]
fn overlapping_translucent_paints_mix_instead_of_replacing() {
    let mut c = Canvas::new(Resolution::HalfBlock, 2, 1);
    c.set_paint(paint(RED, 0, 1).with_opacity(0.5));
    c.fill_rect(0.0, 0.0, 2.0, 1.0);
    c.set_paint(paint(BLUE, 0, 2).with_opacity(0.5));
    c.fill_rect(1.0, 0.0, 2.0, 1.0);
    let mut raster = Raster::new(2, 1);
    raster.reset(2, 1, Some(Rgb(0, 0, 0)));
    c.composite(&mut raster, 0, 0);
    let (a, b) = (raster.cell(0, 0).fg.unwrap(), raster.cell(1, 0).fg.unwrap());
    assert_eq!(a.2, 0, "只有红色：{a}");
    assert!(b.0 > 40 && b.2 > 80, "重叠处红蓝都在：{b}");
}

#[test]
fn translucent_paint_does_not_blend_with_itself() {
    let mut c = Canvas::new(Resolution::Braille, 1, 1);
    c.set_paint(paint(RED, 0, 1).with_opacity(0.5));
    c.plot(0, 0);
    c.plot(0, 0);
    c.line(0.0, 0.0, 0.0, 0.9);
    let mut raster = Raster::new(1, 1);
    raster.reset(1, 1, Some(Rgb(0, 0, 0)));
    c.composite(&mut raster, 0, 0);
    assert_eq!(
        raster.cell(0, 0).fg,
        Some(Rgb(0, 0, 0).lerp(RED, 128.0 / 255.0))
    );
}

#[test]
fn braille_stroke_keeps_lower_fill_as_background() {
    let mut raster = Raster::new(1, 1);
    raster.put(0, 0, '█', Style::fg(GREEN));
    let mut c = Canvas::new(Resolution::Braille, 1, 1);
    c.set_paint(paint(BLUE, 0, 1));
    c.line(0.0, 0.5, 0.99, 0.5);
    c.composite(&mut raster, 0, 0);
    let cell = raster.cell(0, 0);
    assert_eq!(
        (cell.fg, cell.bg),
        (Some(BLUE), Some(GREEN)),
        "下层填充没有被擦掉"
    );
}

#[test]
fn stroke_over_fill_in_same_braille_cell_keeps_both_colors() {
    let mut c = Canvas::new(Resolution::Braille, 1, 1);
    c.set_paint(paint(GREEN, 0, 1));
    c.fill_rect(0.0, 0.0, 1.0, 1.0);
    c.set_paint(paint(BLUE, 0, 1));
    c.line(0.0, 0.1, 0.99, 0.1);
    let r = render(&c, 1, 1);
    let cell = r.cell(0, 0);
    assert_eq!((cell.fg, cell.bg), (Some(BLUE), Some(GREEN)));
    assert_eq!(cell.ch, '\u{2809}', "只有描边的点");
}

#[test]
fn translucent_fill_over_line_keeps_the_line_glyph() {
    let mut raster = Raster::new(1, 1);
    raster.reset(1, 1, Some(Rgb(0, 0, 0)));
    raster.put(0, 0, '⠒', Style::fg(GREEN));
    let mut c = Canvas::new(Resolution::Quadrant, 1, 1);
    c.set_paint(paint(RED, 0, 1).with_opacity(0.4));
    c.fill_rect(0.0, 0.0, 1.0, 1.0);
    c.composite(&mut raster, 0, 0);
    let cell = raster.cell(0, 0);
    assert_eq!(cell.ch, '⠒', "下层的线仍然可见");
    assert_eq!(cell.fg, Some(GREEN.lerp(RED, 102.0 / 255.0)));
    assert_eq!(cell.bg, Some(Rgb(0, 0, 0).lerp(RED, 102.0 / 255.0)));
}

#[test]
fn translucent_fill_over_grid_line_matches_fill_over_blank_without_background() {
    // 背景未知：网格线（没有图元的线条字形）上的半透明填充与空白处的填充一模一样，不出条纹。
    let mut raster = Raster::new(3, 1);
    raster.put(0, 0, '┄', Style::default().with(attr::DIM));
    raster.put(1, 0, '⠒', Style::fg(GREEN));
    let mut c = Canvas::new(Resolution::HalfBlock, 3, 1);
    c.set_paint(paint(RED, 0, 1).with_opacity(0.4));
    c.fill_rect(0.0, 0.0, 3.0, 1.0);
    c.composite(&mut raster, 0, 0);
    let blank = raster.cell(2, 0);
    assert_eq!(blank.attrs & attr::DIM, attr::DIM);
    for x in 0..2 {
        let grid = raster.cell(x, 0);
        assert_eq!(
            (grid.ch, grid.fg, grid.bg, grid.attrs),
            (blank.ch, blank.fg, blank.bg, blank.attrs),
            "第 {x} 格"
        );
    }
}

#[test]
fn translucent_fill_without_background_keeps_data_line_glyph() {
    let mut raster = Raster::new(1, 1);
    raster.put(0, 0, '⠒', Style::fg(GREEN));
    raster.set_hit(0, 0, 7);
    let mut c = Canvas::new(Resolution::HalfBlock, 1, 1);
    c.set_paint(paint(RED, 0, 1).with_opacity(0.4));
    c.fill_rect(0.0, 0.0, 1.0, 1.0);
    c.composite(&mut raster, 0, 0);
    assert_eq!(raster.cell(0, 0).ch, '⠒', "图元画的线仍然可见");
}

#[test]
fn rough_lines_wobble_deterministically_and_fills_get_an_outline() {
    let draw = |rough: f64| {
        let mut c = Canvas::new(Resolution::Braille, 20, 6);
        c.set_rough(rough);
        c.set_paint(paint(RED, 1, 0));
        c.line(0.0, 3.0, 20.0, 3.0);
        let mut r = Raster::new(20, 6);
        c.composite(&mut r, 0, 0);
        r.to_plain()
    };
    let straight = draw(0.0);
    let rough = draw(1.5);
    assert_ne!(straight, rough);
    assert_eq!(rough, draw(1.5));
    let rows = |s: &str| s.lines().filter(|l| !l.trim().is_empty()).count();
    assert!(rows(&rough) >= rows(&straight));
}

#[test]
fn translucent_levels_without_background_stay_distinguishable() {
    // 背景未知时不同透明度不只剩"弱化 / 不弱化"两档：同一颜色按透明度褪色。
    let mut seen = Vec::new();
    for a in [0.15, 0.35, 0.6, 0.9] {
        let mut c = Canvas::new(Resolution::HalfBlock, 1, 1);
        c.set_paint(paint(BLUE, 0, 1).with_opacity(a));
        c.fill_rect(0.0, 0.0, 1.0, 1.0);
        let cell = render(&c, 1, 1).cell(0, 0);
        assert!(!seen.contains(&(cell.fg, cell.attrs)), "{a}: {cell:?}");
        seen.push((cell.fg, cell.attrs));
    }
}

#[test]
fn same_colour_translucent_overlap_accumulates_without_background() {
    // 两条同色半透明的带（桑基图的边）重叠的地方比单独一条更实。
    let mut c = Canvas::new(Resolution::HalfBlock, 2, 1);
    c.set_paint(paint(BLUE, 0, 1).with_opacity(0.3));
    c.fill_rect(0.0, 0.0, 2.0, 1.0);
    c.set_paint(paint(BLUE, 0, 2).with_opacity(0.3));
    c.fill_rect(1.0, 0.0, 2.0, 1.0);
    let r = render(&c, 2, 1);
    assert_ne!(r.cell(0, 0).fg, r.cell(1, 0).fg);
}

#[test]
fn two_translucent_colours_in_one_cell_avoid_dark_background_without_backdrop() {
    // 背景未知、半格里上下两种半透明颜色：不把其中一种画成"假定深色底"的背景色（浅色终端上是一道黑纹），
    // 整格画成弱化前景。
    let mut c = Canvas::new(Resolution::HalfBlock, 1, 1);
    c.set_paint(paint(BLUE, 0, 1).with_opacity(0.4));
    c.fill_rect(0.0, 0.0, 1.0, 0.5);
    c.set_paint(paint(RED, 0, 2).with_opacity(0.3));
    c.fill_rect(0.0, 0.5, 1.0, 1.0);
    let cell = render(&c, 1, 1).cell(0, 0);
    assert_eq!(cell.bg, None, "{cell:?}");
    assert_ne!(cell.attrs & attr::DIM, 0);
    // 只有下半半透明、上半不透明：换成互补字形，半透明的作弱化前景。
    let mut c = Canvas::new(Resolution::HalfBlock, 1, 1);
    c.set_paint(paint(BLUE, 0, 1));
    c.fill_rect(0.0, 0.0, 1.0, 0.5);
    c.set_paint(paint(RED, 0, 2).with_opacity(0.3));
    c.fill_rect(0.0, 0.5, 1.0, 1.0);
    let cell = render(&c, 1, 1).cell(0, 0);
    assert_eq!((cell.ch, cell.bg), ('▄', Some(BLUE)), "{cell:?}");
    assert_ne!(cell.attrs & attr::DIM, 0);
}

#[test]
fn braille_over_dense_braille_does_not_show_the_lower_line_as_background() {
    // K 线：实体（盲文）画在密集的影线盲文上，点缝里不该露出一块影线颜色。
    let mut raster = Raster::new(1, 1);
    raster.put(0, 0, '⣿', crate::raster::Style::fg(RED));
    let mut c = Canvas::new(Resolution::Braille, 1, 1);
    c.set_paint(paint(BLUE, 0, 1));
    c.fill_rect(0.0, 0.0, 1.0, 1.0);
    c.composite(&mut raster, 0, 0);
    assert_eq!(raster.cell(0, 0).bg, None);
}
