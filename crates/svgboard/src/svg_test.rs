use crate::raster_test::{board, samples};
use crate::{Options, Scene};

#[test]
fn the_normalized_document_shows_the_same_picture() {
    for (name, source) in samples() {
        let scene = Scene::parse(&source, &Options::default()).unwrap();
        let again = Scene::parse(&scene.to_svg("p-"), &Options::default()).unwrap();
        assert_eq!(
            (again.width, again.height),
            (scene.width, scene.height),
            "{name}"
        );
        let [a, b] = [&scene, &again].map(|s| s.raster_board(1.0).unwrap().unwrap());
        let far = a
            .rgba
            .iter()
            .zip(&b.rgba)
            .filter(|(a, b)| a.abs_diff(**b) > 24)
            .count();
        let share = far as f64 / a.rgba.len() as f64;
        assert!(share < 0.002, "{name}: {share}");
    }
}

#[test]
fn nothing_in_it_runs_or_leads_outside() {
    let scene = board(
        r##"<script>alert(1)</script><style>@import url(http://x/y.css); .a{fill:url(http://x/z)}</style>
        <foreignObject><img src="x" onerror="alert(2)"/></foreignObject><rect class="a" onclick="alert(3)" width="9" height="9"/>
        <a href=" java&#10;Script:alert(4)"><g id="a&quot; onload=&quot;x"><title>&lt;/title&gt;&lt;script&gt;alert(5)</title><rect width="9" height="9"/></g></a>
        <image href="http://x/y.png" width="9" height="9"/><text y="30">&lt;b onx=1&gt;</text>"##,
    );
    let svg = scene.to_svg("b1-");
    for word in [
        "<script",
        "<foreignObject",
        "<img",
        " onclick",
        " onerror",
        " onload=\"",
        "http://x",
        "<style",
        "<a ",
    ] {
        assert!(!svg.contains(word), "{word} in {svg}");
    }
    assert!(!svg.contains("javascript"));
    let left_out = |note: &String| note.contains("a link that runs something is left out");
    assert!(scene.notes.iter().any(left_out), "{:?}", scene.notes);
    assert!(svg.contains("<title>&lt;/title&gt;&lt;script&gt;alert(5)</title>"));
}

#[test]
fn layers_carry_the_numbers_of_the_steps_their_id_and_their_words() {
    let scene = board(
        r##"<title>流程</title><linearGradient id="g"><stop/><stop offset="1" stop-color="red"/></linearGradient><rect width="9" height="9" fill="url(#g)"/>
        <g id="cpu" opacity=".5" transform="translate(5 5)"><rect width="9" height="9"/><text y="20">CPU 占用</text></g>"##,
    );
    let svg = scene.to_svg("b1-");
    assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.contains(r#"viewBox="0 0 100 100" role="img" aria-label="流程">"#));
    assert!(svg.contains(r#"<g data-layer="0">"#));
    assert!(svg.contains(
        r#"<g data-layer="1" data-id="cpu" data-part="0" opacity="0.5" aria-label="CPU 占用">"#
    ));
    assert!(svg.contains("url(#b1-") && svg.contains("id=\"b1-"));
    assert_eq!(svg.matches("data-layer=").count(), scene.layers.len());
    assert!(!svg.contains("<text"), "text is outlines");
}
