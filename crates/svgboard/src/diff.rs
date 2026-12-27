//! From one version of a board to the next: which layer stays, moves, changes, comes or goes.
//!
//! Layers are paired by `id` and part. The steps are in drawing order and complete: drawing the frame
//! of every step, in order, gives the picture at that moment. They are plain numbers (`serde` feature),
//! so a web page plays the same change from [`Step::frames`].
use crate::affine::{Affine, Rect};
use crate::scene::{Layer, Scene};
use std::collections::HashMap;

/// Which version a layer is taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum Side {
    /// The one shown before.
    Old,
    /// The one to show.
    New,
}

/// What happens to a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum StepKind {
    /// Same drawing, same place: its pixels can be used on.
    Keep,
    /// Same drawing at another place, size, turn or opacity.
    Move,
    /// Another drawing under the same `id`: this one appears over the old one …
    Appear,
    /// … and the old one goes once it is covered, so that nothing shines through in between.
    Vanish,
    /// New: fades in.
    Enter,
    /// Gone: fades out.
    Exit,
}

/// One layer on its way.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Step {
    /// What happens.
    pub kind: StepKind,
    /// Which version the layer is in.
    pub side: Side,
    /// Its number there: [`Scene::layers`], and `data-layer` of [`Scene::to_svg`].
    pub index: usize,
    /// Applied to the layer as it stands in its version, at the start.
    pub from: Affine,
    /// The same at the end.
    pub to: Affine,
    /// The point that moves straight, in that version: the layer's middle.
    pub pivot: (f32, f32),
    /// Opacity at the start and at the end.
    pub opacity: (f32, f32),
    /// The part of the way, 0 to 1, in which the opacity changes.
    pub fade: (f32, f32),
}

/// A layer at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Frame {
    /// How far the change is, 0 to 1.
    pub at: f32,
    /// Applied to the layer as it stands in its version.
    pub transform: Affine,
    /// Opacity.
    pub opacity: f32,
}

/// The change from one version to the next.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Transition {
    /// The layers, the lowest first.
    pub steps: Vec<Step>,
}

impl Transition {
    /// Whether anything is to be seen on the way. Example: the same board again -> false.
    pub fn moves(&self) -> bool {
        self.steps.iter().any(|step| step.kind != StepKind::Keep)
    }
}

impl Step {
    /// The layer when the change is `at` (0 to 1) of its way; easing is the host's. Example: a circle
    /// that goes 160 to the right, at 0.5 -> drawn 80 left of its new place.
    pub fn at(&self, at: f32) -> Frame {
        let at = at.clamp(0.0, 1.0);
        let (start, end) = self.fade;
        let faded = ((at - start) / (end - start).max(f32::EPSILON)).clamp(0.0, 1.0);
        let transform = match self.from == self.to {
            true => self.from,
            false => self.from.between(&self.to, self.pivot, at),
        };
        Frame {
            at,
            transform,
            opacity: self.opacity.0 + (self.opacity.1 - self.opacity.0) * faded,
        }
    }

    /// The way in `count` even pieces for a player that goes straight between frames, with the moments
    /// where the fading begins and ends. Example: 2 -> frames at 0, 0.5 and 1.
    pub fn frames(&self, count: usize) -> Vec<Frame> {
        let count = count.max(1);
        let mut moments: Vec<f32> = (0..=count).map(|i| i as f32 / count as f32).collect();
        moments.extend([self.fade.0, self.fade.1]);
        moments.sort_by(f32::total_cmp);
        moments.dedup();
        moments.into_iter().map(|at| self.at(at)).collect()
    }
}

/// How `new` comes out of `old`. Example: `ball` at another place, `note` gone, `box` added ->
/// [Exit note, Move ball, Enter box] in drawing order.
pub fn diff(old: &Scene, new: &Scene) -> Transition {
    let key = |layer: &Layer| (layer.id.clone(), layer.part);
    let olds: HashMap<_, usize> = old.layers.iter().map(key).zip(0..).collect();
    let mut pairs: Vec<Option<usize>> = Vec::with_capacity(new.layers.len());
    let mut goes_to = vec![None; old.layers.len()];
    for (index, layer) in new.layers.iter().enumerate() {
        let from = olds.get(&key(layer)).copied();
        if let Some(from) = from {
            goes_to[from] = Some(index);
        }
        pairs.push(from);
    }
    // A layer that goes keeps its place above the one it stood on.
    let mut going: Vec<Vec<usize>> = vec![Vec::new(); new.layers.len() + 1];
    let mut below = 0;
    for (index, to) in goes_to.iter().enumerate() {
        match to {
            Some(to) => below = to + 1,
            None => going[below].push(index),
        }
    }
    let mut steps = Vec::new();
    let leave = |steps: &mut Vec<Step>, indexes: &[usize]| {
        for index in indexes {
            let layer = &old.layers[*index];
            steps.push(Step {
                opacity: (layer.opacity, 0.0),
                ..still(StepKind::Exit, Side::Old, *index, layer)
            });
        }
    };
    leave(&mut steps, &going[0]);
    for (index, from) in pairs.into_iter().enumerate() {
        let layer = &new.layers[index];
        match from {
            None => steps.push(Step {
                opacity: (0.0, layer.opacity),
                ..still(StepKind::Enter, Side::New, index, layer)
            }),
            Some(from) => pair(&mut steps, (from, &old.layers[from]), (index, layer)),
        }
        leave(&mut steps, &going[index + 1]);
    }
    Transition { steps }
}

/// A layer that stays as it is in its version.
fn still(kind: StepKind, side: Side, index: usize, layer: &Layer) -> Step {
    Step {
        kind,
        side,
        index,
        from: Affine::IDENTITY,
        to: Affine::IDENTITY,
        pivot: layer.bounds.center(),
        opacity: (layer.opacity, layer.opacity),
        fade: (0.0, 1.0),
    }
}

/// The steps of a layer that is in both versions. Example: the same circle at another place -> Move;
/// another colour -> Vanish and Appear.
fn pair(steps: &mut Vec<Step>, (from, old): (usize, &Layer), (to, new): (usize, &Layer)) {
    let same = old.content.same(&new.content);
    let faded = (old.opacity - new.opacity).abs() > 1e-3;
    if same && !faded && old.transform.near(&new.transform) {
        return steps.push(still(StepKind::Keep, Side::New, to, new));
    }
    if same && let Some(back) = new.transform.inverse() {
        return steps.push(Step {
            from: old.transform.mul(&back),
            opacity: (old.opacity, new.opacity),
            ..still(StepKind::Move, Side::New, to, new)
        });
    }
    // Both go the way together; what stands outside any element with an `id` has no way.
    let way = match new.id.is_empty() {
        true => (0.0, 0.0),
        false => way(&old.bounds, &new.bounds),
    };
    steps.push(Step {
        to: Affine::translate(way.0, way.1),
        opacity: (old.opacity, 0.0),
        fade: (0.5, 1.0),
        ..still(StepKind::Vanish, Side::Old, from, old)
    });
    steps.push(Step {
        from: Affine::translate(-way.0, -way.1),
        opacity: (0.0, new.opacity),
        fade: (0.0, 0.5),
        ..still(StepKind::Appear, Side::New, to, new)
    });
}

/// From the middle of one place to that of another.
fn way(from: &Rect, to: &Rect) -> (f32, f32) {
    let ((x, y), (to_x, to_y)) = (from.center(), to.center());
    (to_x - x, to_y - y)
}
