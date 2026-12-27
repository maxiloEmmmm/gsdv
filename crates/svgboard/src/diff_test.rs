use crate::raster_test::board;
use crate::{Affine, Side, Step, StepKind, Transition, diff};
use StepKind::{Appear, Enter, Exit, Keep, Move, Vanish};

/// The change between two 100×100 boards.
fn change(old: &str, new: &str) -> Transition {
    diff(&board(old), &board(new))
}

/// What happens, in drawing order.
fn kinds(change: &Transition) -> Vec<StepKind> {
    change.steps.iter().map(|step| step.kind).collect()
}

/// Where a step's layer starts, from its place in its version.
fn start(step: &Step) -> (f32, f32) {
    let from = step.at(0.0).transform;
    (from.e.round(), from.f.round())
}

#[test]
fn the_same_picture_keeps_everything() {
    let source = r#"<rect width="9" height="9"/><text id="t" x="20" y="50">你好 abc</text>"#;
    let change = change(source, source);
    assert_eq!(kinds(&change), [Keep, Keep]);
    assert!(!change.moves());
}

#[test]
fn another_place_however_it_is_written_is_a_move() {
    let ways = [
        (
            r#"<circle id="a" cx="20" cy="50" r="9"/>"#,
            r#"<circle id="a" cx="80" cy="50" r="9"/>"#,
        ),
        (
            r#"<text id="a" x="10" y="50">office 你好</text>"#,
            r#"<text id="a" x="70" y="50">office 你好</text>"#,
        ),
        (
            r#"<g id="a"><rect width="9" height="9"/></g>"#,
            r#"<g id="a" transform="translate(60 0)"><rect width="9" height="9"/></g>"#,
        ),
        (
            r#"<rect id="a" width="9" height="9" transform="translate(5)"/>"#,
            r#"<rect id="a" x="60" width="9" height="9" transform="translate(5)"/>"#,
        ),
        (
            r##"<linearGradient id="g"><stop/><stop offset="1" stop-color="red"/></linearGradient><path id="a" d="M0 0h9v9z" fill="url(#g)"/>"##,
            r##"<linearGradient id="g"><stop/><stop offset="1" stop-color="red"/></linearGradient><path id="a" d="M60 0h9v9z" fill="url(#g)"/>"##,
        ),
        (
            r##"<clipPath id="c"><circle r="5"/></clipPath><g id="a" clip-path="url(#c)"><rect width="9" height="9"/></g>"##,
            r##"<clipPath id="c"><circle r="5"/></clipPath><g id="a" clip-path="url(#c)" transform="translate(60)"><rect width="9" height="9"/></g>"##,
        ),
    ];
    for (old, new) in ways {
        let change = change(old, new);
        assert_eq!(kinds(&change), [Move], "{new}");
        assert_eq!(start(&change.steps[0]), (-60.0, 0.0), "{new}");
        assert!(change.steps[0].at(1.0).transform.near(&Affine::IDENTITY));
        assert_eq!(change.steps[0].at(0.5).transform.e.round(), -30.0);
    }
}

#[test]
fn a_turn_a_size_and_an_opacity_go_over_evenly() {
    let turned = change(
        r#"<rect id="a" x="40" y="40" width="20" height="20"/>"#,
        r#"<rect id="a" x="40" y="40" width="20" height="20" transform="rotate(90 50 50)"/>"#,
    );
    let half = turned.steps[0].at(0.5).transform;
    // Its middle stays, its size too, and it has 45° left to go.
    let (x, y) = half.apply(50.0, 50.0);
    assert!((x - 50.0).abs() < 0.01 && (y - 50.0).abs() < 0.01);
    assert!((half.a.hypot(half.b) - 1.0).abs() < 1e-4);
    assert!((half.b.atan2(half.a).to_degrees() + 45.0).abs() < 0.01);
    let grown = change(
        r#"<g id="a" transform="scale(1)"><rect width="10" height="10"/></g>"#,
        r#"<g id="a" transform="scale(3)" opacity=".5"><rect width="10" height="10"/></g>"#,
    );
    assert_eq!(kinds(&grown), [Move]);
    let half = grown.steps[0].at(0.5);
    assert!((half.transform.a - 2.0 / 3.0).abs() < 1e-3);
    assert_eq!(half.opacity, 0.75);
    // Mirrored: no turn leads there, but it arrives.
    let mirrored = change(
        r#"<g id="a"><path d="M0 0h20v5z"/></g>"#,
        r#"<g id="a" transform="translate(50) scale(-1 1)"><path d="M0 0h20v5z"/></g>"#,
    );
    assert_eq!(kinds(&mirrored), [Move]);
    assert!(mirrored.steps[0].at(1.0).transform.near(&Affine::IDENTITY));
}

#[test]
fn another_drawing_appears_over_the_old_one_without_a_gap() {
    let change = change(
        r#"<rect id="a" x="0" width="20" height="20" fill="red"/>"#,
        r#"<rect id="a" x="60" width="20" height="20" fill="blue"/>"#,
    );
    assert_eq!(kinds(&change), [Vanish, Appear]);
    let [old, new] = [&change.steps[0], &change.steps[1]];
    assert_eq!((old.side, new.side), (Side::Old, Side::New));
    for at in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let (old, new) = (old.at(at), new.at(at));
        assert_eq!(
            old.opacity.max(new.opacity),
            1.0,
            "one of them covers at {at}"
        );
        // Both are at the same place all the way: 60 apart in their own versions.
        assert!((old.transform.e - new.transform.e - 60.0).abs() < 0.01);
    }
}

#[test]
fn a_bar_that_grows_keeps_its_edge_and_words_are_not_stretched() {
    let bar = change(
        r#"<rect id="a" x="20" width="40" height="8"/>"#,
        r#"<rect id="a" x="20" width="80" height="8"/>"#,
    );
    let [old, new] = [&bar.steps[0], &bar.steps[1]];
    for at in [0.0, 0.3, 1.0] {
        let (old, new) = (old.at(at).transform, new.at(at).transform);
        let right = 60.0 + 40.0 * at;
        for (edge, goal) in [
            (old.apply(20.0, 0.0), 20.0),
            (new.apply(20.0, 0.0), 20.0),
            (old.apply(60.0, 0.0), right),
            (new.apply(100.0, 0.0), right),
        ] {
            assert!((edge.0 - goal).abs() < 0.05, "{edge:?} {goal} at {at}");
        }
    }
    let words = change(
        r#"<text id="a" y="20">62%</text>"#,
        r#"<text id="a" y="20">62% and more</text>"#,
    );
    for step in &words.steps {
        let half = step.at(0.5).transform;
        assert_eq!((half.a, half.d), (1.0, 1.0));
    }
}

#[test]
fn what_comes_and_goes_keeps_the_drawing_order() {
    let change = change(
        r#"<rect id="a" width="9" height="9"/><rect id="gone" width="8" height="8"/><rect id="b" width="7" height="7"/><rect id="top" width="6" height="6"/>"#,
        r#"<rect id="b" width="7" height="7"/><rect id="new" width="5" height="5"/><rect id="a" width="9" height="9"/>"#,
    );
    // `gone` stood on `a`, `top` on `b`: they go where these are now.
    assert_eq!(kinds(&change), [Keep, Exit, Enter, Keep, Exit]);
    let index: Vec<(Side, usize)> = change.steps.iter().map(|s| (s.side, s.index)).collect();
    use Side::{New, Old};
    assert_eq!(index, [(New, 0), (Old, 3), (New, 1), (New, 2), (Old, 1)]);
    assert_eq!(change.steps[2].at(0.5).opacity, 0.5);
    assert_eq!(change.steps[1].at(1.0).opacity, 0.0);
}

#[test]
fn small_changes_are_seen() {
    let base =
        r##"<rect id="a" width="20" height="20" fill="#102030" stroke="#000" stroke-width="2"/>"##;
    let other = [
        ("#102030", "#102031"),
        (r#"stroke-width="2""#, r#"stroke-width="2.1""#),
        (r#"height="20""#, r#"height="20.5""#),
        (
            r##"stroke="#000""##,
            r##"stroke="#000" stroke-dasharray="4""##,
        ),
        (r##"stroke="#000""##, r##"stroke="#000" fill-opacity=".9""##),
        (r##"stroke="#000""##, r##"stroke="#000" rx="3""##),
    ];
    for (from, to) in other {
        let change = change(base, &base.replace(from, to));
        assert_eq!(kinds(&change), [Vanish, Appear], "{to}");
    }
}

#[test]
fn a_player_gets_the_moments_where_fading_begins_and_ends() {
    let change = change(
        r#"<rect id="a" width="20" height="20" fill="red"/>"#,
        r#"<rect id="a" width="20" height="20" fill="blue"/>"#,
    );
    let at: Vec<f32> = change.steps[1]
        .frames(1)
        .iter()
        .map(|frame| frame.at)
        .collect();
    assert_eq!(at, [0.0, 0.5, 1.0]);
}

#[cfg(feature = "serde")]
#[test]
fn a_change_can_be_sent_to_a_page() {
    let change = change(
        r#"<rect id="a" width="20" height="20"/>"#,
        r#"<rect id="a" x="9" width="20" height="20"/>"#,
    );
    let sent = serde_json::to_string(&change).unwrap();
    assert!(
        sent.contains(r#""kind":"move","side":"new","index":0"#),
        "{sent}"
    );
    assert_eq!(serde_json::from_str::<Transition>(&sent).unwrap(), change);
}
