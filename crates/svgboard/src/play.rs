//! What of a board is drawn at a moment: at rest its layers, on the way from one version to the next
//! the layers of both. A version that comes while the board is still moving starts where everything
//! is just then. It knows no clock: the host says how far the change is.
use crate::affine::Affine;
use crate::diff::{Frame, Side, Step, StepKind, diff};
use crate::scene::{Layer, Scene};

/// How long a change takes, in milliseconds.
pub const DURATION_MS: u32 = 450;

/// The way through a change: slow, fast, slow (the CSS curve `cubic-bezier(0.65, 0, 0.35, 1)`).
/// Example: 0 -> 0, 0.5 -> 0.5, 0.25 -> 0.06, 1 -> 1.
pub fn ease(at: f32) -> f32 {
    let at = at.clamp(0.0, 1.0);
    match at < 0.5 {
        true => 4.0 * at * at * at,
        false => 1.0 - (-2.0 * at + 2.0).powi(3) / 2.0,
    }
}

/// A layer on its way. `S` is the host's handle to a version, e.g. an `Arc` with its textures' key.
#[derive(Debug, Clone)]
pub struct Sprite<S> {
    /// The version it is taken from; `step.index` is its number there.
    pub of: S,
    /// Its way.
    pub step: Step,
    /// How far from the way's start it stood when the change began; gone at the end.
    lead: Affine,
    /// The same for its opacity.
    lead_opacity: f32,
}

impl<S> Sprite<S> {
    /// The layer when the change is `at` (0 to 1) of its way. Example: a circle caught half way of an
    /// earlier change -> at 0 where it was caught, at 1 at its new place.
    pub fn at(&self, at: f32) -> Frame {
        let frame = self.step.at(at);
        let lead = self.lead.between(&Affine::IDENTITY, self.step.pivot, at);
        Frame {
            transform: match self.lead == Affine::IDENTITY {
                true => frame.transform,
                false => lead.mul(&frame.transform),
            },
            opacity: (frame.opacity + self.lead_opacity * (1.0 - at)).clamp(0.0, 1.0),
            ..frame
        }
    }

    /// A layer as it stands in its version.
    fn still(of: S, index: usize, layer: &Layer) -> Self {
        Self {
            of,
            step: Step::still(StepKind::Keep, Side::New, index, layer),
            lead: Affine::IDENTITY,
            lead_opacity: 0.0,
        }
    }
}

/// A board on the screen. Example: `Play::still(a)`, then `play.change(b, 1.0)` -> the way from a to b.
#[derive(Debug, Clone)]
pub struct Play<S> {
    /// The version shown at the end of the way.
    shown: S,
    /// The layers to draw, the lowest first.
    sprites: Vec<Sprite<S>>,
}

impl<S: Clone + AsRef<Scene>> Play<S> {
    /// A board at rest.
    pub fn still(shown: S) -> Self {
        let layers = shown.as_ref().layers.iter().enumerate();
        let sprites = layers
            .map(|(index, layer)| Sprite::still(shown.clone(), index, layer))
            .collect();
        Self { shown, sprites }
    }

    /// The version it shows or goes to.
    pub fn shown(&self) -> &S {
        &self.shown
    }

    /// The layers to draw, the lowest first; [`Sprite::at`] says where.
    pub fn sprites(&self) -> &[Sprite<S>] {
        &self.sprites
    }

    /// Whether anything is to be seen on the way. Example: the same drawing written another way ->
    /// false.
    pub fn moves(&self) -> bool {
        self.sprites.iter().any(|one| {
            one.step.kind != StepKind::Keep
                || one.lead != Affine::IDENTITY
                || one.lead_opacity.abs() > 1e-3
        })
    }

    /// Go to `new` from where everything is when the present change is `at` of its way (1: at rest).
    /// Example: a ball half way from 20 to 180 that shall now go back -> it turns round at 100.
    pub fn change(&self, new: S, at: f32) -> Self {
        let old = self.shown.as_ref();
        // Where the layers of the shown version are now, and what is still seen of the one before it,
        // each with the layer of the shown version it lies under.
        let mut now: Vec<Option<Frame>> = vec![None; old.layers.len()];
        let mut left: Vec<Sprite<S>> = Vec::new();
        let mut under: Vec<(Option<usize>, Sprite<S>)> = Vec::new();
        for sprite in &self.sprites {
            let frame = sprite.at(at);
            if sprite.step.side == Side::New {
                now[sprite.step.index] = Some(frame);
                let above = Some(sprite.step.index);
                under.extend(left.drain(..).map(|one| (above, one)));
            } else if frame.opacity > 0.01 {
                left.push(Self::leaving(sprite, &frame));
            }
        }
        under.extend(left.drain(..).map(|one| (None, one)));
        let mut under = under.into_iter().peekable();
        let mut sprites = Vec::new();
        let steps = diff(old, new.as_ref()).steps;
        let mut placed = vec![false; old.layers.len()];
        for step in steps {
            let was = match step.side {
                Side::Old => Some(step.index),
                Side::New => step.before,
            };
            if let Some(was) = was {
                placed[was] = true;
                while let Some((_, one)) =
                    under.next_if(|(above, _)| above.is_some_and(|i| placed[i]))
                {
                    sprites.push(one);
                }
            }
            let caught = was.and_then(|was| Some((now[was]?, &old.layers[was])));
            sprites.push(Sprite {
                of: match step.side {
                    Side::Old => self.shown.clone(),
                    Side::New => new.clone(),
                },
                lead: caught.map_or(Affine::IDENTITY, |(frame, _)| frame.transform),
                lead_opacity: caught.map_or(0.0, |(frame, layer)| match step.kind {
                    // It comes up from nothing over the old one, which carries what is seen now.
                    StepKind::Appear => 0.0,
                    _ => frame.opacity - layer.opacity,
                }),
                step,
            });
        }
        sprites.extend(under.map(|(_, one)| one));
        Self {
            shown: new,
            sprites,
        }
    }

    /// A layer that was already going when another change came: it goes on fading where it is.
    fn leaving(sprite: &Sprite<S>, frame: &Frame) -> Sprite<S> {
        Sprite {
            of: sprite.of.clone(),
            step: Step {
                kind: StepKind::Exit,
                from: frame.transform,
                to: frame.transform,
                opacity: (frame.opacity, 0.0),
                fade: (0.0, 1.0),
                ..sprite.step.clone()
            },
            lead: Affine::IDENTITY,
            lead_opacity: 0.0,
        }
    }
}
