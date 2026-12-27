//! The drawing board: whatever an LLM wants to draw, written as one SVG document.
//!
//! The document is always given whole. [`Scene::parse`] turns it into named layers, [`diff`] pairs the
//! layers of two versions by their `id` and says how each one goes over, [`Scene::raster`] gives the
//! pixels of one layer, and [`Scene::to_svg`] gives the same picture as a normalized document a browser
//! draws itself. So the desktop and the web page show one and the same reading of the source.
//!
//! | Module | What it owns |
//! |---|---|
//! | [`source`] | what LLMs write: limits, small repairs, which elements get a layer, what is not drawn |
//! | [`fonts`] | the one table of system fonts and which face draws a character |
//! | [`images`] | pictures inside the board: only what the caller's resolver hands out |
//! | [`scene`] | layers in drawing order |
//! | [`content`] | whether two layers hold the same drawing, wherever it stands |
//! | [`diff`](mod@diff) | the steps from one version to the next |
//! | [`play`] | what of a board is drawn at a moment, also when a change comes while one is under way |
//! | [`raster`] | pixels of a layer |
//! | [`hit`] | what a point shows: a hint, a link |
//! | [`svg`] | the normalized document for a browser |
//!
//! Nothing in a board runs and nothing is fetched. All of it is CPU work without a UI toolkit: parse,
//! diff and raster belong on a background thread, [`Step::at`] is cheap enough for every frame.
//!
//! ```
//! use svgboard::{Options, Scene, diff};
//! let a = r#"<svg viewBox="0 0 200 100"><circle id="ball" cx="20" cy="50" r="10"/></svg>"#;
//! let b = a.replace(r#"cx="20""#, r#"cx="180""#);
//! let (a, b) = (Scene::parse(a, &Options::default()).unwrap(), Scene::parse(&b, &Options::default()).unwrap());
//! let change = diff(&a, &b);
//! assert_eq!(change.steps[0].kind, svgboard::StepKind::Move);
//! assert_eq!(change.steps[0].at(0.5).transform.e, -80.0); // half way: 80 left of its new place
//! ```
#![warn(missing_docs)]

pub mod affine;
pub mod content;
pub mod diff;
pub mod fonts;
pub mod hit;
pub mod images;
pub mod play;
pub mod raster;
pub mod scene;
pub mod source;
pub mod svg;

/// The XML reader, for hosts that look into [`Scene::to_svg`].
pub use resvg::usvg::roxmltree as xml;

pub use affine::{Affine, Rect};
pub use diff::{Frame, Side, Step, StepKind, Transition, diff};
pub use fonts::load_fonts;
pub use hit::Hit;
pub use play::{Play, Sprite};
pub use raster::{Image, RasterError};
pub use scene::{Layer, Scene};
pub use source::{Error, Options};

#[cfg(test)]
mod diff_test;
#[cfg(test)]
mod play_test;
#[cfg(test)]
mod raster_test;
#[cfg(test)]
mod scene_test;
#[cfg(test)]
mod source_test;
#[cfg(test)]
mod svg_test;
