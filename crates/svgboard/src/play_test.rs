//! What is drawn while a board goes from one version to the next, and when a change comes in between.
use crate::diff::{Side, StepKind};
use crate::play::Play;
use crate::{Options, Scene};
use std::sync::Arc;

/// The host's handle in these tests.
#[derive(Clone)]
struct Handle(Arc<Scene>);

impl AsRef<Scene> for Handle {
    fn as_ref(&self) -> &Scene {
        &self.0
    }
}

/// A board with `inner`.
fn board(inner: &str) -> Handle {
    let source = format!("<svg viewBox=\"0 0 200 100\">{inner}</svg>");
    Handle(Arc::new(
        Scene::parse(&source, &Options::default()).unwrap(),
    ))
}

/// A ball at `x`.
fn ball(x: u32) -> String {
    format!("<circle id=\"ball\" cx=\"{x}\" cy=\"50\" r=\"10\"/>")
}

/// Where the middle of the uppermost layer `id` is drawn, and how opaque.
fn place(play: &Play<Handle>, id: &str, at: f32) -> (f32, f32) {
    let sprites = play.sprites().iter().rev();
    let mut found = sprites.filter(|one| one.of.as_ref().layers[one.step.index].id == id);
    let one = found.next().expect("the layer is drawn");
    let frame = one.at(at);
    let (x, _) = one.of.as_ref().layers[one.step.index].bounds.center();
    (frame.transform.apply(x, 50.0).0, frame.opacity)
}

#[test]
fn a_change_goes_from_the_old_place_to_the_new() {
    let play = Play::still(board(&ball(20)));
    assert!(!play.moves());
    let play = play.change(board(&ball(180)), 1.0);
    assert!(play.moves());
    assert_eq!(place(&play, "ball", 0.0), (20.0, 1.0));
    assert_eq!(place(&play, "ball", 0.5), (100.0, 1.0));
    assert_eq!(place(&play, "ball", 1.0), (180.0, 1.0));
    assert!(!play.change(board(&ball(180)), 1.0).moves());
}

#[test]
fn a_change_that_comes_on_the_way_starts_where_everything_is() {
    let play = Play::still(board(&ball(20))).change(board(&ball(180)), 1.0);
    let back = play.change(board(&ball(20)), 0.5);
    assert_eq!(place(&back, "ball", 0.0).0, 100.0);
    assert_eq!(place(&back, "ball", 1.0).0, 20.0);
    // The same version again on the way: it only goes on to its place.
    let on = play.change(board(&ball(180)), 0.5);
    assert!(on.moves());
    assert_eq!(place(&on, "ball", 0.0).0, 100.0);
    assert_eq!(place(&on, "ball", 1.0).0, 180.0);
}

#[test]
fn what_fades_goes_on_fading_from_where_it_is() {
    let note = "<rect id=\"note\" x=\"0\" y=\"0\" width=\"40\" height=\"40\"/>";
    let play = Play::still(board(&format!("{note}{}", ball(100))));
    let play = play.change(board(&ball(100)), 1.0);
    assert_eq!(place(&play, "note", 0.5).1, 0.5);
    let next = play.change(board(&ball(120)), 0.5);
    let first = &next.sprites()[0];
    assert_eq!(
        (first.step.kind, first.step.side),
        (StepKind::Exit, Side::Old)
    );
    assert_eq!(place(&next, "note", 0.0).1, 0.5);
    assert_eq!(place(&next, "note", 1.0).1, 0.0);
    // It comes in again while it goes: the new one from nothing, the old one goes on.
    let again = play.change(board(&format!("{note}{}", ball(100))), 0.5);
    let notes = again
        .sprites()
        .iter()
        .filter(|one| one.of.as_ref().layers[one.step.index].id == "note");
    let ends: Vec<(f32, f32)> = notes
        .map(|one| (one.at(0.0).opacity, one.at(1.0).opacity))
        .collect();
    assert_eq!(ends, [(0.0, 1.0), (0.5, 0.0)]);
    // Half entered, then gone: no jump to full.
    let enter = Play::still(board("")).change(board(note), 1.0);
    let gone = enter.change(board(""), 0.5);
    assert_eq!(place(&gone, "note", 0.0).1, 0.5);
    assert_eq!(place(&gone, "note", 1.0).1, 0.0);
}
