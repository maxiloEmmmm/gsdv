//! Boards of a text: read once, kept while written the same, gone over when rewritten.
use super::*;
use crate::workspace::board_view::BoardViews;
use crate::workspace::markdown_preview::parse;

/// A text with a board whose ball is at `x`, and words around it.
fn text(words: &str, x: u32) -> Vec<MarkdownBlock> {
    let mut blocks = parse(&format!(
        "{words}\n\n```svg\n<svg viewBox=\"0 0 200 100\"><circle id=\"ball\" cx=\"{x}\" cy=\"50\" r=\"10\"/></svg>\n```\n"
    ));
    read_boards(&mut blocks, &Place::default(), false);
    blocks
}

/// The one board of a text.
fn board(blocks: &[MarkdownBlock]) -> &BoardBlock {
    let mut found = Vec::new();
    collect_boards(blocks, &mut found);
    found[0]
}

/// Its drawing.
fn drawing(blocks: &[MarkdownBlock]) -> BoardRef {
    BoardRef(board(blocks).board.clone().unwrap().unwrap())
}

#[test]
fn a_board_written_as_before_is_the_same_reading() {
    let first = text("One.", 20);
    let around = text("Two.", 20);
    let moved = text("Two.", 21);
    assert!(drawing(&first).is(&drawing(&around)));
    assert!(!drawing(&first).is(&drawing(&moved)));
    // On the other theme too, as it does not draw with the page's colour.
    let mut dark = parse(
        "```svg\n<svg viewBox=\"0 0 200 100\"><circle id=\"ball\" cx=\"20\" cy=\"50\" r=\"10\"/></svg>\n```\n",
    );
    read_boards(&mut dark, &Place::default(), true);
    assert!(drawing(&first).is(&drawing(&dark)));
    let colour = |dark: bool| {
        let mut blocks = parse(
            "```svg\n<svg viewBox=\"0 0 9 9\"><path stroke=\"currentColor\" d=\"M0 0h9\"/></svg>\n```\n",
        );
        read_boards(&mut blocks, &Place::default(), dark);
        blocks
    };
    let (light, night) = (colour(false), colour(true));
    assert!(!drawing(&light).is(&drawing(&night)));
}

#[test]
fn an_error_names_the_line() {
    let mut blocks = parse("```svg\n<svg viewBox=\"0 0 9 9\">\n<g>\n</svg>\n```\n");
    read_boards(&mut blocks, &Place::default(), false);
    let error = board(&blocks).board.clone().unwrap().unwrap_err();
    assert!(error.starts_with("line 3"), "{error}");
}

#[test]
fn a_rewritten_board_goes_on_from_what_is_shown() {
    let (first, second) = (text("One.", 20), text("One.", 180));
    let mut views = BoardViews::default();
    assert!(views.sync(&first));
    let (old, new) = (board(&first).id, board(&second).id);
    views.put_shown(old, Some(Shown::new(drawing(&first))));
    assert!(views.sync(&second) && !views.contains(old));
    let mut shown = views.take_shown(new).expect("what was shown of it");
    let start = Instant::now();
    shown.go(&drawing(&second), start);
    let middle = start + Duration::from_millis(u64::from(svgboard::play::DURATION_MS) / 2);
    assert_eq!((shown.at(start), shown.at(middle)), (0.0, 0.5));
    assert!(shown.settle(middle));
    assert!(!shown.settle(start + Duration::from_secs(1)));
    // Written the same: nothing happens.
    shown.go(&drawing(&second), middle);
    assert!(!shown.settle(middle));
}

#[test]
fn pixels_stay_within_the_limit_however_far_it_is_zoomed() {
    let blocks = text("", 20);
    let board = drawing(&blocks).0;
    let asked = board.params(1.0, 2.0, 16_384);
    assert_eq!((asked.scale, asked.ppp), (1.0, 2.0));
    let far = board.params(400.0, 2.0, 16_384);
    let px = far.scale * far.ppp;
    assert!(px < 800.0 && px * 200.0 <= 16_384.0, "{px}");
}
