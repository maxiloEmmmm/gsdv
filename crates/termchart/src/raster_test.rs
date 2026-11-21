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
