//! A board as layers in drawing order.
//!
//! An element with an `id` is a layer; what stands between two of them without an `id` is one layer
//! too, a **run**. A group with an `id` around elements with their own is not drawn as one: its own
//! runs carry its `id` with a part number, so moving the group moves all of them. Where a group clips,
//! masks, filters or fades its content as one, it stays one layer, whatever ids are inside.
use crate::affine::{Affine, Rect};
use crate::content::Content;
use crate::hit::Region;
use crate::source::{Error, MAX_SIDE, Mark, Options, Prepared, prepare};
use crate::{fonts, images};
use resvg::usvg::{self, BlendMode, Group, Node, Transform, Tree};
use std::collections::HashMap;
use std::sync::Mutex;

/// Most layers of a board; with more ids only the outer ones count, then none.
pub const MAX_LAYERS: usize = 1_000;

/// A parsed board. Example: `<svg viewBox="0 0 200 100"><rect …/><g id="cpu">…</g></svg>` -> 200×100,
/// layers ["" (the rect), "cpu"].
#[derive(Debug)]
pub struct Scene {
    /// Width in board units.
    pub width: f32,
    /// Height in board units.
    pub height: f32,
    /// The board's `<title>`.
    pub title: Option<String>,
    /// The layers, the lowest first.
    pub layers: Vec<Layer>,
    /// What will not show, for the agent, e.g. "line 4: <foreignObject> is not drawn: …".
    pub notes: Vec<String>,
    /// It draws with `currentColor`, so it is made for the page's own background; otherwise it is drawn
    /// for white paper.
    pub follows_theme: bool,
    /// Areas with a hint or a link, the lowest first.
    pub(crate) regions: Vec<Region>,
    /// The parsed document.
    pub(crate) tree: Tree,
}

/// One layer. Its pixels are [`Scene::raster`], without its opacity.
#[derive(Debug)]
pub struct Layer {
    /// The `id` in the source; empty for a run outside any element with one.
    pub id: String,
    /// Which run of that `id` it is, from 0; an element drawn as one has 0.
    pub part: u32,
    /// Where it is on the board, e.g. for a circle of radius 10 at (50, 50) -> {40, 40, 20, 20}.
    pub bounds: Rect,
    /// From its own space, which starts at its own upper left corner, to the board.
    pub transform: Affine,
    /// 0 to 1, to be applied by whoever puts the layers together.
    pub opacity: f32,
    /// The words in it, one line for each `<text>`, for copying and for screen readers.
    pub text: String,
    /// What it shows, wherever it stands.
    pub(crate) content: Content,
    /// What is drawn, in order.
    pub(crate) nodes: Vec<Drawn>,
}

/// A node that is drawn as it is.
#[derive(Debug, Clone)]
pub(crate) struct Drawn {
    /// Child numbers from the root, e.g. [0, 3].
    pub path: Vec<usize>,
    /// From the space of its parent to the board.
    pub parent: Transform,
}

/// What a group holds, looked at once.
#[derive(Debug, Clone, Copy, Default)]
struct Holds {
    /// An element with an `id`, itself or below.
    ids: bool,
    /// A hint, a link or an `id`, itself or below.
    marks: bool,
    /// Something that mixes with what is under the group (`mix-blend-mode`).
    blends: bool,
}

impl Scene {
    /// Read a board. Runs for milliseconds: call it on a background thread. Example:
    /// `<svg viewBox="0 0 9 9"/>` -> an empty 9×9 board; `<svg><g></svg>` -> Err at line 1.
    pub fn parse(source: &str, options: &Options<'_>) -> Result<Self, Error> {
        let prepared = prepare(source, options)?;
        let missing = Mutex::new(Vec::new());
        let read = usvg::Options {
            // As in a browser.
            font_family: "sans-serif".to_owned(),
            font_size: 16.0,
            image_href_resolver: images::resolver(options.images, &missing),
            font_resolver: fonts::resolver(),
            fontdb: fonts::table(),
            ..usvg::Options::default()
        };
        let tree = Tree::from_str(&prepared.text, &read).map_err(|e| Error::whole(e.to_string()));
        drop(read);
        let tree = tree?;
        let (width, height) = (tree.size().width(), tree.size().height());
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(Error::whole(format!(
                "the board is {width}×{height}; a side may have at most {MAX_SIDE}"
            )));
        }
        let mut builder = Builder::new(&tree, &prepared);
        builder.build();
        let Builder {
            layers, regions, ..
        } = builder;
        let mut notes = prepared.notes;
        notes.extend(missing.into_inner().unwrap_or_else(|e| e.into_inner()));
        let mut boxes = Vec::new();
        find_boxes(tree.root(), &mut boxes);
        if !boxes.is_empty() {
            let signs = boxes.join(" ");
            notes.push(format!("no installed font has: {signs}"));
        }
        Ok(Self {
            width,
            height,
            title: prepared.title,
            layers,
            notes,
            follows_theme: prepared.follows_theme,
            regions,
            tree,
        })
    }

    /// The node at child numbers `path`. Example: [0, 3] -> the fourth child of the first.
    pub(crate) fn node(&self, path: &[usize]) -> Option<&Node> {
        node_at(self.tree.root(), path)
    }
}

/// See [`Scene::node`].
fn node_at<'a>(root: &'a Group, path: &[usize]) -> Option<&'a Node> {
    let (first, rest) = path.split_first()?;
    let node = root.children().get(*first)?;
    match (rest.is_empty(), node) {
        (true, _) => Some(node),
        (false, Node::Group(group)) => node_at(group, rest),
        (false, _) => None,
    }
}

/// Where the walk is: the element with an `id` around it.
#[derive(Debug, Clone)]
struct Owner {
    /// Its `id`, empty at the root.
    id: String,
    /// From its space to the board; at the root nothing, so a run there never counts as moved.
    space: Transform,
}

/// The walk that finds the layers.
struct Builder<'a> {
    /// The document.
    tree: &'a Tree,
    /// What the groups stand for.
    prepared: &'a Prepared,
    /// What each group holds, by its address.
    holds: HashMap<*const Group, Holds>,
    /// Whether an `id` inside a group with one makes a layer.
    nested: bool,
    /// Layers so far.
    layers: Vec<Layer>,
    /// Areas so far.
    regions: Vec<Region>,
    /// Layers of each `id` so far.
    parts: HashMap<String, u32>,
    /// The run being gathered: its nodes, each with the way from the owner's space.
    run: Vec<(Drawn, Transform)>,
}

impl<'a> Builder<'a> {
    /// A walk over `tree`; every group is looked at once.
    fn new(tree: &'a Tree, prepared: &'a Prepared) -> Self {
        let mut builder = Self {
            tree,
            prepared,
            holds: HashMap::new(),
            nested: true,
            layers: Vec::new(),
            regions: Vec::new(),
            parts: HashMap::new(),
            run: Vec::new(),
        };
        builder.look(tree.root());
        builder
    }

    /// The mark of a group, if it stands for an element of the source.
    fn mark(&self, group: &Group) -> Option<&'a Mark> {
        (!group.id().is_empty()).then(|| self.prepared.mark(group.id()))?
    }

    /// The `id` that makes a group a layer.
    fn id(&self, group: &Group) -> Option<&'a str> {
        self.mark(group)?.id.as_deref()
    }

    /// Note what `group` and all below hold.
    fn look(&mut self, group: &'a Group) -> Holds {
        let mark = self.mark(group);
        let mut holds = Holds {
            ids: mark.is_some_and(|mark| mark.id.is_some()),
            marks: mark.is_some_and(|mark| *mark != Mark::default()),
            blends: false,
        };
        for child in group.children() {
            if let Node::Group(child) = child {
                let below = self.look(child);
                holds.ids |= below.ids;
                holds.marks |= below.marks;
                holds.blends |= below.blends;
            }
        }
        // What is put together apart from the rest mixes only within itself.
        let apart = group.should_isolate() && group.blend_mode() == BlendMode::Normal;
        holds.blends = (holds.blends && !apart) || group.blend_mode() != BlendMode::Normal;
        self.holds.insert(group, holds);
        holds
    }

    /// Whether an `id` is somewhere below `group`, itself left out.
    fn ids_below(&self, group: &Group) -> bool {
        group.children().iter().any(|child| match child {
            Node::Group(child) => self.holds[&(&raw const **child)].ids,
            _ => false,
        })
    }

    /// Find the layers. A layer that mixes with what is under it cannot be put on alone: such a board
    /// is one layer. Too many ids: only the outer ones, then one layer.
    fn build(&mut self) {
        let root = self.tree.root();
        let blends = self.holds[&(root as *const Group)].blends;
        for nested in [true, false] {
            self.nested = nested;
            (self.layers, self.parts) = Default::default();
            if !blends {
                let owner = Owner {
                    id: String::new(),
                    space: Transform::identity(),
                };
                self.walk(root, &mut Vec::new(), Transform::identity(), &owner);
                self.end_run(&owner);
            }
            if !blends && self.layers.len() <= MAX_LAYERS {
                break;
            }
        }
        if blends || self.layers.len() > MAX_LAYERS {
            (self.layers, self.parts) = Default::default();
            let owner = Owner {
                id: String::new(),
                space: Transform::identity(),
            };
            for index in 0..root.children().len() {
                self.add(vec![index], Transform::identity(), &owner);
            }
            self.end_run(&owner);
        }
        self.find_regions(root, Transform::identity());
    }

    /// Visit the children of `group`, whose space goes to the board by `at`.
    fn walk(&mut self, group: &'a Group, path: &mut Vec<usize>, at: Transform, owner: &Owner) {
        for (index, child) in group.children().iter().enumerate() {
            path.push(index);
            match child {
                Node::Group(inner) if self.holds[&(&raw const **inner)].ids => {
                    let inside = at.pre_concat(inner.transform());
                    match self.id(inner) {
                        Some(id) => {
                            self.end_run(owner);
                            let own = Owner {
                                id: id.to_owned(),
                                space: inside,
                            };
                            let split = self.nested && self.ids_below(inner);
                            if split && !inner.should_isolate() {
                                self.walk(inner, path, inside, &own);
                                self.end_run(&own);
                            } else {
                                self.whole(inner, path, at, &own.id);
                            }
                        }
                        None if inner.should_isolate() => self.add(path.clone(), at, owner),
                        None => self.walk(inner, path, inside, owner),
                    }
                }
                _ => self.add(path.clone(), at, owner),
            }
            path.pop();
        }
    }

    /// Put a node into the run.
    fn add(&mut self, path: Vec<usize>, parent: Transform, owner: &Owner) {
        let back = owner.space.invert().unwrap_or_default();
        let way = back.pre_concat(parent);
        self.run.push((Drawn { path, parent }, way));
    }

    /// Make the gathered run a layer of `owner`.
    fn end_run(&mut self, owner: &Owner) {
        let run = std::mem::take(&mut self.run);
        if !run.is_empty() {
            self.layer(&owner.id, owner.space, 1.0, run);
        }
    }

    /// Make the element `group` one layer. Its own transform and opacity, and those of the groups that
    /// hold nothing else, become the layer's: a change of them is a move, not another drawing.
    fn whole(&mut self, group: &'a Group, path: &[usize], parent: Transform, id: &str) {
        let (mut group, mut path) = (group, path.to_vec());
        let (mut parent, mut opacity) = (parent, 1.0);
        loop {
            // Only faded, or nothing at all.
            let open = group.clip_path().is_none()
                && group.mask().is_none()
                && group.filters().is_empty()
                && group.children().iter().all(can_be_drawn);
            if !open {
                // The element as it is, in the space of its content.
                let way = group.transform().invert().unwrap_or_default();
                let space = parent.pre_concat(group.transform());
                let drawn = Drawn { path, parent };
                return self.layer(id, space, opacity, vec![(drawn, way)]);
            }
            opacity *= group.opacity().get();
            parent = parent.pre_concat(group.transform());
            if let [Node::Group(only)] = group.children() {
                path.push(0);
                group = only;
                continue;
            }
            let child = |index| {
                let path = [path.as_slice(), &[index]].concat();
                (Drawn { path, parent }, Transform::identity())
            };
            let nodes = (0..group.children().len()).map(child).collect();
            return self.layer(id, parent, opacity, nodes);
        }
    }

    /// Add a layer of nodes in `space`; each comes with the way from its parent's space to that one.
    fn layer(&mut self, id: &str, space: Transform, opacity: f32, run: Vec<(Drawn, Transform)>) {
        let root = self.tree.root();
        let nodes = run
            .iter()
            .filter_map(|(drawn, way)| Some((node_at(root, &drawn.path)?, *way)));
        let nodes: Vec<(&Node, Transform)> = nodes.collect();
        if !nodes.iter().any(|(node, _)| shows(node)) {
            return;
        }
        let around = |on_board: bool| {
            let boxes = nodes.iter().zip(&run).map(|((node, way), (drawn, _))| {
                let to = if on_board { drawn.parent } else { *way };
                bounds_of(node, to)
            });
            boxes.reduce(|all, one| all.union(&one)).unwrap_or_default()
        };
        // At the root a run stays where it is: its place is part of what it shows.
        let origin = match id {
            "" => (0.0, 0.0),
            _ => {
                let own = around(false);
                (own.x, own.y)
            }
        };
        let shift = Transform::from_translate(-origin.0, -origin.1);
        let content = Content::of(
            nodes
                .iter()
                .map(|(node, way)| (*node, shift.pre_concat(*way))),
        );
        let mut text = Vec::new();
        for (node, _) in &nodes {
            words(node, &mut text);
        }
        let mut text = text.join("\n");
        if let Some(stopper) = fonts::stopper() {
            text = text.replace(stopper, "");
        }
        let part = self.parts.entry(id.to_owned()).or_default();
        self.layers.push(Layer {
            id: id.to_owned(),
            part: *part,
            bounds: around(true),
            transform: space.pre_translate(origin.0, origin.1).into(),
            opacity,
            text,
            content,
            nodes: run.into_iter().map(|(drawn, _)| drawn).collect(),
        });
        *part += 1;
    }

    /// Gather the areas with a hint or a link; one inside another comes later and is above it.
    fn find_regions(&mut self, group: &'a Group, at: Transform) {
        for child in group.children() {
            let Node::Group(inner) = child else {
                continue;
            };
            if !self.holds[&(&raw const **inner)].marks {
                continue;
            }
            let inside = at.pre_concat(inner.transform());
            if let Some(mark) = self.mark(inner)
                && (mark.title.is_some() || mark.link.is_some())
            {
                self.regions.push(Region {
                    id: mark.id.clone(),
                    title: mark.title.clone(),
                    link: mark.link.clone(),
                    area: inner.stroke_bounding_box().into(),
                    transform: inside.into(),
                });
            }
            self.find_regions(inner, inside);
        }
    }
}

/// Gather the characters that show as a box because no installed font has them, each once, at most ten.
fn find_boxes(group: &Group, boxes: &mut Vec<String>) {
    for node in group.children() {
        match node {
            Node::Group(group) => find_boxes(group, boxes),
            Node::Text(text) => {
                let glyphs = text
                    .layouted()
                    .iter()
                    .flat_map(|span| &span.positioned_glyphs);
                for glyph in glyphs.filter(|glyph| glyph.id.0 == 0) {
                    let ours = fonts::stopper().is_some_and(|c| glyph.text.starts_with(c));
                    if !ours && boxes.len() < 10 && !boxes.contains(&glyph.text) {
                        boxes.push(glyph.text.clone());
                    }
                }
            }
            _ => {}
        }
    }
}

/// Whether the renderer draws `node` when asked for it alone: it skips a line without area. Example:
/// `<line y1="5" y2="5"/>` -> false; a group around it -> true.
fn can_be_drawn(node: &Node) -> bool {
    match node {
        Node::Path(path) => {
            let area = path.bounding_box();
            !path.is_visible() || (area.width() > 0.0 && area.height() > 0.0)
        }
        _ => true,
    }
}

/// Whether anything of a node can be seen. Example: a group whose picture is missing -> false.
fn shows(node: &Node) -> bool {
    match node {
        Node::Group(group) => group.children().iter().any(shows),
        Node::Path(path) => path.is_visible(),
        Node::Image(image) => image.is_visible(),
        Node::Text(_) => true,
    }
}

/// What a node covers when drawn through `at`, strokes and filters included. Example: a turned group
/// -> the upright box around its turned content.
fn bounds_of(node: &Node, at: Transform) -> Rect {
    let (area, at): (Rect, Transform) = match node {
        Node::Group(group) => {
            let area = group.layer_bounding_box().to_rect().into();
            (area, at.pre_concat(group.transform()))
        }
        Node::Path(path) => (path.stroke_bounding_box().into(), at),
        Node::Image(image) => (image.bounding_box().into(), at),
        Node::Text(text) => {
            let drawn = Rect::from(text.stroke_bounding_box());
            (drawn.union(&text.bounding_box().into()), at)
        }
    };
    area.under(&at.into())
}

/// Add the words of a node to `lines`, one for each `<text>`.
fn words(node: &Node, lines: &mut Vec<String>) {
    match node {
        Node::Group(group) => group.children().iter().for_each(|node| words(node, lines)),
        Node::Text(text) => {
            let chunks = text.chunks().iter().map(|chunk| chunk.text().trim());
            let line = chunks.collect::<Vec<_>>().join(" ");
            if !line.trim().is_empty() {
                lines.push(line);
            }
        }
        _ => {}
    }
}
