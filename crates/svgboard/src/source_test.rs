use crate::raster_test::board;
use crate::source::{MAX_DEPTH, MAX_SOURCE};
use crate::{Options, Scene};

/// The error of a source.
fn error(source: &str) -> String {
    match Scene::parse(source, &Options::default()) {
        Ok(_) => panic!("no error: {source}"),
        Err(error) => error.to_string(),
    }
}

/// The size of a source.
fn size(source: &str) -> (f32, f32) {
    let scene = Scene::parse(source, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    (scene.width, scene.height)
}

#[test]
fn an_error_names_the_line_of_the_source() {
    let open = "\n\n<svg viewBox=\"0 0 9 9\">\n  <g>\n</svg>";
    assert!(error(open).starts_with("line 5: "), "{}", error(open));
    assert_eq!(
        error("<div>hi</div>"),
        "the root element must be <svg>, not <div>"
    );
    assert!(error("a picture").starts_with("line 1"));
    assert!(error("<svg width=\"0\" height=\"9\"/>").contains("size"));
}

#[test]
fn the_size_comes_from_what_is_given() {
    assert_eq!(size(r#"<svg viewBox="0 0 300 200"/>"#), (300.0, 200.0));
    assert_eq!(size(r#"<svg width="300" height="200"/>"#), (300.0, 200.0));
    assert_eq!(
        size(r#"<svg width="600" viewBox="0 0 300 200"/>"#),
        (600.0, 400.0)
    );
    assert_eq!(
        size(r#"<svg width="100%" viewBox="0 0 300 200"/>"#),
        (300.0, 200.0)
    );
    // Nothing given: as far as the drawing goes.
    assert_eq!(
        size(r#"<svg><rect x="20" width="50" height="40"/></svg>"#),
        (70.0, 40.0)
    );
}

#[test]
fn what_is_usually_meant_is_repaired() {
    let scene = board(
        r##"<style>:root{--c:#ff0000}</style><text id="t" y="20">R&D &rarr; a &lt; b</text>
        <rect id="v" width="9" height="9" fill="var(--c)"/><rect id="w" width="9" height="9" fill="var(--none, #ff0000)"/>
        <rect id="x" width="9" height="9" fill="#ff0000" xlink:href="#v"/>"##,
    );
    assert_eq!(scene.layers[0].text, "R&D → a < b");
    for index in 1..4 {
        let image = scene.raster(index, 1.0).unwrap().unwrap();
        let middle = (5 * image.width as usize + 5) * 4;
        assert_eq!(
            image.rgba[middle..middle + 4],
            [255, 0, 0, 255],
            "layer {index}"
        );
    }
    let moved =
        board(r#"<rect id="a" width="9" height="9" style="transform: translate(10px, 5px)"/>"#);
    assert_eq!(
        (moved.layers[0].bounds.x, moved.layers[0].bounds.y),
        (10.0, 5.0)
    );
    let old = r#"<?xml version="1.0"?><!-- a > b --><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg width="9" height="9"/>"#;
    assert_eq!(size(old), (9.0, 9.0));
}

#[test]
fn style_sheets_still_match_beside_the_groups_put_in() {
    let scene = board(
        r#"<style>.k > rect{fill:red} rect:first-child{opacity:.5}</style>
        <g class="k"><rect id="a" width="9" height="9"/><rect id="b" width="9" height="9"/></g>"#,
    );
    let red = |index| {
        let image = scene.raster(index, 1.0).unwrap().unwrap();
        image.rgba[(5 * image.width as usize + 5) * 4]
    };
    assert_eq!((red(0), red(1)), (255, 255));
    assert_eq!(
        (scene.layers[0].opacity, scene.layers[1].opacity),
        (0.5, 1.0)
    );
}

#[test]
fn what_would_take_too_long_is_refused() {
    let large = format!("<svg>{}</svg>", " ".repeat(MAX_SOURCE));
    assert!(error(&large).contains("larger than"));
    let deep = MAX_DEPTH + 2;
    let nested = format!(
        "<svg viewBox=\"0 0 9 9\">{}{}</svg>",
        "<g>".repeat(deep),
        "</g>".repeat(deep)
    );
    assert!(error(&nested).contains("nested"));
    // Each group draws the one before ten times: 10^9 rectangles from ten lines.
    let mut bomb =
        r#"<svg viewBox="0 0 9 9"><defs><rect id="u0" width="1" height="1"/>"#.to_owned();
    for i in 1..10 {
        let one = format!("<use href=\"#u{}\"/>", i - 1);
        bomb += &format!("<g id=\"u{i}\">{}</g>", one.repeat(10));
    }
    assert!(error(&(bomb + "</defs><use href=\"#u9\"/></svg>")).contains("elements"));
    assert!(error(r#"<svg viewBox="0 0 90000 9"/>"#).contains("at most"));
    let around = "<svg viewBox=\"0 0 9 9\">\n<g id=\"a\"><use href=\"#b\"/></g>\n<g id=\"b\"><use href=\"#a\"/></g></svg>";
    assert_eq!(
        error(around),
        "line 2: a <use> in this element draws the element itself"
    );
}

#[test]
fn what_will_not_show_is_told_with_its_line() {
    let scene = board(
        "<rect width=\"9\" height=\"9\" fill=\"url(#sky)\"/>\n<foreignObject><p>hi</p></foreignObject>\n\
        <rect width=\"9\" height=\"9\"><animate/></rect><circle r=\"3\"><animate/></circle>\n<script>x()</script>",
    );
    assert_eq!(
        scene.notes,
        [
            "line 1: nothing has the id \"sky\" that <rect> refers to",
            "line 2: <foreignObject> is not drawn: write <text> with one <tspan> for each line",
            "line 3: <animate> is not drawn (2 times): send the next picture with the same ids instead, it moves there",
            "line 4: <script> is not drawn: nothing in a board runs",
        ]
    );
}

#[test]
fn a_point_shows_the_uppermost_hint_and_link() {
    let scene = board(
        r#"<title>Board</title><a href="docs/a.md"><g id="box"><title>outer</title><rect width="50" height="50"/>
        <circle cx="20" cy="20" r="5"><title>inner</title></circle></g></a>
        <g transform="translate(80 80) rotate(45)"><rect id="turned" x="-10" y="-10" width="20" height="20"><title>turned</title></rect></g>"#,
    );
    assert_eq!(scene.title.as_deref(), Some("Board"));
    let at = |x, y| scene.hit(x, y).map(|hit| (hit.title, hit.link));
    assert_eq!(at(20.0, 20.0), Some((Some("inner"), Some("docs/a.md"))));
    assert_eq!(at(45.0, 45.0), Some((Some("outer"), Some("docs/a.md"))));
    assert_eq!(at(80.0, 80.0), Some((Some("turned"), None)));
    assert_eq!(at(71.0, 71.0), None, "beside the turned square");
    assert_eq!(at(60.0, 10.0), None);
    let names: Vec<&str> = scene.layers.iter().map(|layer| layer.id.as_str()).collect();
    assert_eq!(names, ["box", "turned"], "a hint alone makes no layer");
}
