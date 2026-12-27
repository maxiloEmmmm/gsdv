use crate::raster_test::{board, compose, ink};
use crate::scene::MAX_LAYERS;
use crate::{Options, Scene};

/// Ids with parts, in drawing order, e.g. ["", "cpu", "cpu/1"].
fn names(scene: &Scene) -> Vec<String> {
    let name = |layer: &crate::Layer| match layer.part {
        0 => layer.id.clone(),
        part => format!("{}/{part}", layer.id),
    };
    scene.layers.iter().map(name).collect()
}

#[test]
fn elements_with_an_id_are_layers_and_what_lies_between_is_one() {
    let scene = board(
        r##"<rect width="9" height="9"/><circle r="5"/>
        <rect id="a" width="9" height="9"/><text id="b" y="20">b</text>
        <path d="M0 0H9"/><use id="c" href="#a"/><image id="gone" href="x.png" width="9" height="9"/>
        <a id="d" href="x"><rect width="3" height="3"/></a><svg id="e" width="9" height="9"><rect width="3" height="3"/></svg>"##,
    );
    assert_eq!(names(&scene), ["", "a", "b", "/1", "c", "d", "e"]);
    assert_eq!(scene.layers[0].nodes.len(), 2);
}

#[test]
fn a_group_with_ids_inside_gives_its_own_parts_its_id() {
    let scene = board(
        r#"<g id="card" transform="translate(10 0)"><rect width="50" height="50"/>
        <rect id="bar" width="9" height="9"/><circle r="3"/></g>"#,
    );
    assert_eq!(names(&scene), ["card", "bar", "card/1"]);
    assert_eq!(scene.layers[0].transform.e, 10.0);
}

#[test]
fn what_is_clipped_masked_filtered_or_faded_as_one_stays_one_layer() {
    let scene = board(
        r##"<clipPath id="c"><circle r="20"/></clipPath><filter id="f"><feGaussianBlur stdDeviation="2"/></filter>
        <g id="clipped" clip-path="url(#c)"><rect id="in1" width="50" height="50"/></g>
        <g id="blurred" filter="url(#f)"><rect id="in2" width="50" height="50"/></g>
        <g id="faded" opacity=".5"><rect id="in3" width="50" height="50"/><rect id="in4" width="9" height="9"/></g>"##,
    );
    assert_eq!(names(&scene), ["clipped", "blurred", "faded"]);
    assert_eq!(scene.layers[2].opacity, 0.5);
    let image = scene.raster(0, 1.0).unwrap().unwrap();
    assert_eq!(ink(&image, 45, 45), 0, "outside the clip");
    assert!(ink(&image, 5, 5) > 250, "inside the clip");
}

#[test]
fn an_arrow_and_its_head_are_one_layer_and_a_level_line_is_drawn() {
    let scene = board(
        r##"<defs><marker id="m" markerWidth="6" markerHeight="6" refX="0" refY="3" viewBox="0 0 6 6"><path d="M0 0L6 3L0 6z"/></marker></defs>
        <path id="arrow" d="M10 50H50" stroke="#000" stroke-width="2" marker-end="url(#m)"/><line x1="0" y1="80" x2="90" y2="80" stroke="#000"/>"##,
    );
    assert_eq!(names(&scene), ["arrow", ""]);
    assert!(
        scene.layers[0].bounds.width > 48.0,
        "{:?}",
        scene.layers[0].bounds
    );
    let line = scene.raster(1, 1.0).unwrap().unwrap();
    assert!(ink(&line, 45, 80) > 100);
}

#[test]
fn the_layers_put_together_are_the_board() {
    for (name, source) in crate::raster_test::samples() {
        let scene = Scene::parse(&source, &Options::default()).unwrap();
        for scale in [1.0, 1.5] {
            let whole = scene.raster_board(scale).unwrap().unwrap();
            let layers = compose(&scene, scale);
            let far = whole.rgba.iter().zip(&layers.rgba);
            let far = far.filter(|(a, b)| a.abs_diff(**b) > 24).count();
            let share = far as f64 / whole.rgba.len() as f64;
            assert!(share < 0.0005, "{name} at {scale}: {share}");
        }
    }
}

#[test]
fn a_board_that_mixes_colours_with_what_is_under_is_one_layer() {
    let scene = board(
        r#"<rect id="a" width="50" height="50" fill="red"/><rect id="b" width="50" height="50" fill="lime" style="mix-blend-mode:multiply"/>"#,
    );
    assert_eq!(names(&scene), [""]);
    let image = scene.raster(0, 1.0).unwrap().unwrap();
    let at = ((20 - image.y) as u32 * image.width + (20 - image.x) as u32) as usize * 4;
    assert_eq!(image.rgba[at..at + 4], [0, 0, 0, 255]);
}

#[test]
fn with_too_many_ids_the_outer_ones_count_and_then_none() {
    let inner = |n: usize| (0..n).map(|i| format!(r#"<rect id="r{i}" width="1" height="1"/>"#));
    let many: String = inner(MAX_LAYERS + 5).collect();
    assert_eq!(
        names(&board(&format!(r#"<g id="all">{many}</g>"#))),
        ["all"]
    );
    assert_eq!(names(&board(&many)), [""]);
    let fits: String = inner(MAX_LAYERS).collect();
    assert_eq!(board(&fits).layers.len(), MAX_LAYERS);
}

#[test]
fn the_page_colour_is_used_where_the_source_asks_for_it() {
    let options = Options {
        text_color: Some([10, 200, 30]),
        ..Options::default()
    };
    let draw = |inside: &str| {
        let source = format!(r#"<svg viewBox="0 0 10 10">{inside}</svg>"#);
        let scene = Scene::parse(&source, &options).unwrap();
        let image = scene.raster_board(1.0).unwrap().unwrap();
        (
            [0, 1, 2].map(|c| image.rgba[(5 * 10 + 5) * 4 + c]),
            scene.follows_theme,
        )
    };
    let rect = r#"<rect width="10" height="10" fill="currentColor"/>"#;
    assert_eq!(draw(rect), ([10, 200, 30], true));
    let own = format!(r#"<g color="blue">{rect}</g>"#);
    assert_eq!(draw(&own), ([0, 0, 255], true));
    let plain = r#"<rect width="10" height="10" fill="red"/>"#;
    assert_eq!(draw(plain), ([255, 0, 0], false));
    // What names no colour is black on paper, and the page's colour beside something that takes it.
    let silent = r#"<rect width="10" height="10"/>"#;
    assert_eq!(draw(silent), ([0, 0, 0], false));
    let beside = r#"<path d="M0 0h1" stroke="currentColor"/>"#;
    assert_eq!(draw(&format!("{beside}{silent}")), ([10, 200, 30], true));
    // A root with a colour of its own is not for the page.
    let source = format!(r##"<svg viewBox="0 0 10 10" color="#111">{rect}</svg>"##);
    assert!(!Scene::parse(&source, &options).unwrap().follows_theme);
    // In a mask black still hides.
    let hidden = r##"<mask id="m"><rect width="10" height="10" fill="#fff"/><rect width="10" height="10"/></mask>
        <rect width="10" height="10" fill="red" mask="url(#m)"/>"##;
    assert_eq!(draw(&format!("{beside}{hidden}")), ([0, 0, 0], true));
}

#[test]
fn chinese_beside_latin_and_emoji_is_drawn_and_its_words_are_kept() {
    let scene = board(
        r#"<text id="t" x="0" y="20" font-size="14">config 配置 office ✅ 3</text><text id="m" x="0" y="50" font-family="monospace">ls 查看</text>"#,
    );
    assert_eq!(scene.notes, Vec::<String>::new());
    assert_eq!(scene.layers[0].text, "config 配置 office ✅ 3");
    let width = |text: &str| {
        board(&format!(
            r#"<text id="t" y="20" font-family="monospace">{text}</text>"#
        ))
        .layers[0]
            .bounds
            .width
    };
    // The letters keep their fixed width beside Chinese, where the system has a second face for it.
    if crate::fonts::stopper().is_some() {
        let (thin, wide) = (width("iiiiiiii中"), width("mmmmmmmm中"));
        assert!((thin - wide).abs() < 4.0, "{thin} {wide}");
    }
}

#[test]
fn a_board_can_be_sent_to_another_thread() {
    fn sent<T: Send + Sync>() {}
    sent::<Scene>();
    sent::<crate::Transition>();
}
