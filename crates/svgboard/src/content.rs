//! Whether two layers show the same drawing, wherever they stand.
//!
//! A shape is told apart from its place: the parser writes `cx="20"` and `cx="180"` as two outlines, so
//! outlines are compared from the layer's own corner. Numbers come out of 32-bit arithmetic slightly
//! different at another place, so they are kept and compared with a tolerance; all that is not a place
//! or a size (colours, rules, picture bytes) goes into one hash.
use resvg::usvg::filter::Filter;
use resvg::usvg::tiny_skia_path::PathSegment;
use resvg::usvg::{ClipPath, Fill, Group, ImageKind, Mask, Node, Paint, Path, Stroke, Transform};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Largest difference of two numbers that show the same, in units of the layer.
const TOLERANCE: f32 = 0.02;

/// What a layer shows.
#[derive(Debug, Clone, Default)]
pub struct Content {
    /// All that is not a number to compare: kinds, colours, order.
    kinds: DefaultHash,
    /// Places and sizes from the layer's corner, in order.
    numbers: Vec<f32>,
}

/// A finished hash; its own type only for [`Default`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct DefaultHash(u64);

impl Content {
    /// What nodes show, each drawn through its transform. Example: a circle at (20, 50) moved to the
    /// corner, and one at (180, 50) moved there -> the same.
    pub(crate) fn of<'a>(nodes: impl Iterator<Item = (&'a Node, Transform)>) -> Self {
        let mut reader = Reader {
            hasher: DefaultHasher::new(),
            numbers: Vec::new(),
        };
        for (node, at) in nodes {
            reader.node(node, at);
        }
        Self {
            kinds: DefaultHash(reader.hasher.finish()),
            numbers: reader.numbers,
        }
    }

    /// Whether both show the same. Example: a red and a blue square -> false.
    pub fn same(&self, other: &Self) -> bool {
        let near = |(a, b): (&f32, &f32)| (a - b).abs() <= TOLERANCE + a.abs() * 1e-5;
        self.kinds == other.kinds
            && self.numbers.len() == other.numbers.len()
            && self.numbers.iter().zip(&other.numbers).all(near)
    }
}

/// Reads nodes into numbers and a hash.
struct Reader {
    /// Everything but numbers.
    hasher: DefaultHasher,
    /// The numbers.
    numbers: Vec<f32>,
}

impl Reader {
    /// Add what tells kinds apart, e.g. ("path", rule).
    fn kind(&mut self, kind: impl Hash) {
        kind.hash(&mut self.hasher);
    }

    /// Add a point as it lands. Example: (1, 2) moved by 10 -> 11, 12.
    fn point(&mut self, x: f32, y: f32, at: &Transform) {
        self.numbers.push(x * at.sx + y * at.kx + at.tx);
        self.numbers.push(x * at.ky + y * at.sy + at.ty);
    }

    /// Add how a transform turns and stretches, for sizes given apart from points (stroke width).
    fn stretch(&mut self, at: &Transform) {
        self.numbers.extend([at.sx, at.ky, at.kx, at.sy]);
    }

    /// Add a share of 1 (opacity, a stop's place) so that the tolerance does not hide a change.
    fn share(&mut self, value: f32) {
        self.kind((value * 1000.0).round() as i32);
    }

    /// Add a node drawn through `at`.
    fn node(&mut self, node: &Node, at: Transform) {
        match node {
            Node::Group(group) => self.group(group, at.pre_concat(group.transform())),
            Node::Path(path) => self.path(path, &at),
            Node::Text(text) => self.group(
                text.flattened(),
                at.pre_concat(text.flattened().transform()),
            ),
            Node::Image(image) => {
                self.kind(("image", image.is_visible(), image.rendering_mode() as u8));
                self.point(0.0, 0.0, &at);
                self.point(image.size().width(), image.size().height(), &at);
                self.stretch(&at);
                match image.kind() {
                    ImageKind::SVG(tree) => self.group(tree.root(), Transform::identity()),
                    ImageKind::JPEG(data)
                    | ImageKind::PNG(data)
                    | ImageKind::GIF(data)
                    | ImageKind::WEBP(data) => self.kind(data.as_slice()),
                }
            }
        }
    }

    /// Add a group whose content is drawn through `at`.
    fn group(&mut self, group: &Group, at: Transform) {
        self.kind(("group", group.blend_mode() as u8, group.isolate()));
        self.share(group.opacity().get());
        if let Some(clip) = group.clip_path() {
            self.clip(clip, at);
        }
        if let Some(mask) = group.mask() {
            self.mask(mask, at);
        }
        for filter in group.filters() {
            self.filter(filter, &at);
        }
        self.kind(group.children().len());
        for child in group.children() {
            self.node(child, at);
        }
    }

    /// Add a clip and the one it is clipped by.
    fn clip(&mut self, clip: &ClipPath, at: Transform) {
        self.kind("clip");
        self.group(clip.root(), at.pre_concat(clip.transform()));
        if let Some(clip) = clip.clip_path() {
            self.clip(clip, at);
        }
    }

    /// Add a mask and the one it is masked by.
    fn mask(&mut self, mask: &Mask, at: Transform) {
        self.kind(("mask", mask.kind() as u8));
        self.area(mask.rect(), &at);
        self.group(mask.root(), at);
        if let Some(mask) = mask.mask() {
            self.mask(mask, at);
        }
    }

    /// Add a filter: its steps as they are, its areas as they land.
    fn filter(&mut self, filter: &Filter, at: &Transform) {
        self.kind("filter");
        self.area(filter.rect(), at);
        self.stretch(at);
        for step in filter.primitives() {
            self.area(step.rect(), at);
            self.kind(format!("{:?}{:?}", step.kind(), step.color_interpolation()));
        }
    }

    /// Add a rectangle as it lands.
    fn area(&mut self, area: resvg::usvg::NonZeroRect, at: &Transform) {
        self.point(area.x(), area.y(), at);
        self.point(area.right(), area.bottom(), at);
    }

    /// Add an outline with its paint.
    fn path(&mut self, path: &Path, at: &Transform) {
        let hints = (path.rendering_mode() as u8, path.paint_order() as u8);
        self.kind(("path", path.is_visible(), hints));
        for segment in path.data().segments() {
            match segment {
                PathSegment::MoveTo(p) => {
                    self.kind(0u8);
                    self.point(p.x, p.y, at);
                }
                PathSegment::LineTo(p) => {
                    self.kind(1u8);
                    self.point(p.x, p.y, at);
                }
                PathSegment::QuadTo(p, q) => {
                    self.kind(2u8);
                    self.point(p.x, p.y, at);
                    self.point(q.x, q.y, at);
                }
                PathSegment::CubicTo(p, q, r) => {
                    self.kind(3u8);
                    self.point(p.x, p.y, at);
                    self.point(q.x, q.y, at);
                    self.point(r.x, r.y, at);
                }
                PathSegment::Close => self.kind(4u8),
            }
        }
        if let Some(fill) = path.fill() {
            self.fill(fill, at);
        }
        if let Some(stroke) = path.stroke() {
            self.stroke(stroke, at);
        }
    }

    /// Add how an outline is filled.
    fn fill(&mut self, fill: &Fill, at: &Transform) {
        self.kind(("fill", fill.rule() as u8));
        self.share(fill.opacity().get());
        self.paint(fill.paint(), at);
    }

    /// Add how an outline is drawn.
    fn stroke(&mut self, stroke: &Stroke, at: &Transform) {
        let ends = (stroke.linecap() as u8, stroke.linejoin() as u8);
        self.kind(("stroke", ends));
        self.share(stroke.opacity().get());
        self.stretch(at);
        self.numbers.push(stroke.width().get());
        self.numbers.push(stroke.miterlimit().get());
        self.numbers.push(stroke.dashoffset());
        let dashes = stroke.dasharray().unwrap_or_default();
        self.kind(dashes.len());
        self.numbers.extend(dashes);
        self.paint(stroke.paint(), at);
    }

    /// Add a colour, a gradient or a pattern, placed as it lands.
    fn paint(&mut self, paint: &Paint, at: &Transform) {
        let gradient = match paint {
            Paint::Color(color) => return self.kind((color.red, color.green, color.blue)),
            Paint::LinearGradient(line) => {
                let at = at.pre_concat(line.transform());
                self.point(line.x1(), line.y1(), &at);
                self.point(line.x2(), line.y2(), &at);
                self.stretch(&at);
                (line.spread_method(), line.stops())
            }
            Paint::RadialGradient(circle) => {
                let at = at.pre_concat(circle.transform());
                self.point(circle.cx(), circle.cy(), &at);
                self.point(circle.fx(), circle.fy(), &at);
                self.stretch(&at);
                self.numbers.push(circle.r().get());
                (circle.spread_method(), circle.stops())
            }
            Paint::Pattern(pattern) => {
                self.kind("pattern");
                let at = at.pre_concat(pattern.transform());
                self.area(pattern.rect(), &at);
                return self.group(pattern.root(), at);
            }
        };
        let (spread, stops) = gradient;
        self.kind(("gradient", spread as u8, stops.len()));
        for stop in stops {
            let color = stop.color();
            self.kind((color.red, color.green, color.blue));
            self.share(stop.offset().get());
            self.share(stop.opacity().get());
        }
    }
}
