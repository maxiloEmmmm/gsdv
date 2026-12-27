//! What a point of the board shows: a hint, a link.
use crate::affine::{Affine, Rect};
use crate::scene::Scene;

/// An area with a hint or a link.
#[derive(Debug, Clone)]
pub(crate) struct Region {
    /// The element's `id`, if it has one.
    pub id: Option<String>,
    /// Its `<title>`.
    pub title: Option<String>,
    /// `href` of the `<a>`.
    pub link: Option<String>,
    /// What it covers in its own space.
    pub area: Rect,
    /// From that space to the board.
    pub transform: Affine,
}

/// What is under a point. Example: over `<a href="docs/a.md"><g id="cpu"><title>CPU</title>…` ->
/// {id: Some("cpu"), title: Some("CPU"), link: Some("docs/a.md")}.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hit<'a> {
    /// `id` of the uppermost element that has a hint or a link here.
    pub id: Option<&'a str>,
    /// The uppermost hint.
    pub title: Option<&'a str>,
    /// The uppermost link, as it was written: the host decides what it opens.
    pub link: Option<&'a str>,
}

impl Scene {
    /// What the board shows at a point in its own units; None over nothing with a hint or a link.
    /// Example: (50, 50) over a circle with `<title>CPU</title>` -> its title.
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit<'_>> {
        let mut hit: Option<Hit<'_>> = None;
        for region in self.regions.iter().rev() {
            let inside = region.transform.inverse().is_some_and(|back| {
                let (x, y) = back.apply(x, y);
                region.area.contains(x, y)
            });
            if !inside {
                continue;
            }
            let hit = hit.get_or_insert(Hit {
                id: region.id.as_deref(),
                ..Hit::default()
            });
            hit.title = hit.title.or(region.title.as_deref());
            hit.link = hit.link.or(region.link.as_deref());
        }
        hit
    }
}
