use super::*;

const RED: Rgb = Rgb(255, 0, 0);
const BLUE: Rgb = Rgb(0, 0, 255);

fn paint(color: Rgb, priority: u16, element: u32) -> Paint {
    Paint {
        color,
        priority,
        element,
    }
}

fn render(canvas: &Canvas, w: u16, h: u16) -> Raster {
    let mut raster = Raster::new(w, h);
    canvas.composite(&mut raster, 0, 0);
    raster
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
