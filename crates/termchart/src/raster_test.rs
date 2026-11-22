use super::*;

#[test]
fn wide_chars_take_two_cells_and_overwrite_cleanly() {
    let mut r = Raster::new(6, 1);
    assert_eq!(r.text(0, 0, "中a文", Style::default(), 6), 5);
    assert_eq!(r.row_text(0), "中a文 ");
    // 覆盖宽字符的后半格：前半格变成空格。
    r.put(1, 0, 'x', Style::default());
    assert_eq!(r.row_text(0), " xa文 ");
    // 宽字符放不下时写空格。
    r.put(5, 0, '宽', Style::default());
    assert_eq!(r.cell(5, 0).ch, ' ');
}

#[test]
fn text_truncates_at_max_x_and_keeps_background() {
    let mut r = Raster::new(8, 1);
    r.fill_bg(0, 0, 8, 1, Some(Rgb(1, 2, 3)));
    let used = r.text(1, 0, "hello", Style::fg(Rgb(9, 9, 9)), 4);
    assert_eq!(used, 3);
    assert_eq!(r.to_plain(), " hel\n");
    assert_eq!(r.cell(2, 0).bg, Some(Rgb(1, 2, 3)));
}

#[test]
fn ansi_rows_group_runs_and_reset() {
    let mut r = Raster::new(3, 1);
    r.put(0, 0, 'a', Style::fg(Rgb(255, 0, 0)).with(attr::BOLD));
    r.put(1, 0, 'b', Style::fg(Rgb(255, 0, 0)).with(attr::BOLD));
    let ansi = r.to_ansi(ColorDepth::TrueColor);
    assert_eq!(ansi, "\x1b[0;1;38;2;255;0;0mab\x1b[0m \x1b[0m\n");
    let ansi = r.to_ansi(ColorDepth::Ansi16);
    assert!(ansi.starts_with("\x1b[0;1;91mab"), "{ansi:?}");
}

#[test]
fn hits_record_elements() {
    let mut r = Raster::new(2, 2);
    assert_eq!(r.hit(1, 1), None);
    r.set_hit(1, 1, 7);
    assert_eq!(r.hit(1, 1), Some(7));
    r.reset(2, 2, None);
    assert_eq!(r.hit(1, 1), None);
}

#[test]
fn glyph_on_solid_block_inherits_block_colour_as_background() {
    let mut r = Raster::new(4, 1);
    let red = Rgb(200, 30, 30);
    r.put(0, 0, '█', Style::fg(red));
    r.put(1, 0, '█', Style::fg(red).with(attr::DIM));
    r.put(2, 0, '▀', Style::fg(red));
    r.put(3, 0, '▁', Style::fg(red));
    for x in 0..4 {
        r.put(x, 0, '●', Style::fg(Rgb(255, 255, 255)));
    }
    assert_eq!(r.cell(0, 0).bg, Some(red));
    // 弱化的整格块：背景取同一近似（半亮度），不是终端背景。
    assert_eq!(r.cell(1, 0).bg, Some(dim_bg(red)));
    // 半格盖住一半：取前景色；八分之一的底边：仍是终端背景。
    assert_eq!(r.cell(2, 0).bg, Some(red));
    assert_eq!(r.cell(3, 0).bg, None);
}

#[test]
fn block_coverage_counts_quadrant_and_sextant_cells() {
    assert_eq!(block_coverage('▝'), Some(0.25));
    assert_eq!(block_coverage('▙'), Some(0.75));
    assert_eq!(block_coverage('▉'), Some(0.875));
    assert_eq!(
        block_coverage(crate::canvas::sextant_char(0b111_011)),
        Some(5.0 / 6.0)
    );
    assert_eq!(
        block_coverage(crate::canvas::sextant_char(0b100_000)),
        Some(1.0 / 6.0)
    );
    assert_eq!(block_coverage('⣿'), Some(1.0));
    assert_eq!(block_coverage('⠉'), Some(0.0));
    assert_eq!(block_coverage('a'), None);
}

#[test]
fn small_dot_on_dense_braille_point_keeps_the_point_colour_around_it() {
    // 小点（`·`）画在大散点（满格盲文）上：底色是大点的颜色，不是在大点上挖个洞。
    let mut r = Raster::new(1, 1);
    let big = Rgb(255, 160, 0);
    r.put(0, 0, '⣿', Style::fg(big));
    r.put(0, 0, '·', Style::fg(Rgb(255, 255, 255)));
    assert_eq!(r.cell(0, 0).bg, Some(big));
}
