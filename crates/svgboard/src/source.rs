//! What an LLM writes, made ready for the parser.
//!
//! - **Limits** are checked before anything is laid out: size of the source, elements after `<use>` is
//!   expanded, depth, size of the board.
//! - **Repairs** of what is usually meant: a missing `xmlns`, a bare `&`, HTML entities, `var(--x)`,
//!   `px` and `deg` in a CSS `transform`. No repair adds or removes a line, so errors keep theirs.
//! - **Marks**: the parser keeps an `id` on groups only and draws an arrow head beside its line, not
//!   within. So each drawn element that has an `id`, a `<title>` or a link is put into a group of its
//!   own here, and [`Mark`] remembers what the group stands for. A line is wrapped even without one: a
//!   level line has no area, and only a group without area can be drawn alone.
//! - **Mixed lines** of text name the face of each run of Chinese and of emoji, and get a character
//!   too small to see that keeps plain letters in their own face ([`crate::fonts`] says why).
//! - **Notes** say what will not show (`<foreignObject>`, scripts, animation, unknown references), with
//!   the line: an agent cannot see the picture and has to be told.
use crate::fonts;
use resvg::usvg::roxmltree::{self, Node};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Most bytes of a source (4 MB, pictures inside it included).
pub const MAX_SOURCE: usize = 4 << 20;
/// Most elements of a board once every `<use>` is expanded.
pub const MAX_ELEMENTS: usize = 20_000;
/// Deepest nesting of elements.
pub const MAX_DEPTH: usize = 128;
/// Longest side of a board, in its own units.
pub const MAX_SIDE: f32 = 16_384.0;

/// The SVG namespace.
const SVG_NS: &str = "http://www.w3.org/2000/svg";
/// Whether a link's address is code or a document of its own; a browser skips spaces and control
/// characters in it. Example: " java\nscript:x()" -> true; "docs/a.md:12", "https://a.example" -> false.
fn runs(link: &str) -> bool {
    let plain = link
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace());
    let plain = plain.collect::<String>().to_ascii_lowercase();
    ["javascript:", "vbscript:", "data:"]
        .iter()
        .any(|scheme| plain.starts_with(scheme))
}

/// The namespace of `xlink:href`.
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
/// Start of the `id` of a group made here, e.g. "svgboard:7" -> the mark 7.
const MARK: &str = "svgboard:";

/// Hands out the bytes of a picture the board names, e.g. "docs/a.png" -> its bytes; None: not allowed
/// or not there.
pub type Images<'a> = &'a (dyn Fn(&str) -> Option<Vec<u8>> + Sync);

/// How to read a source.
#[derive(Clone, Copy, Default)]
pub struct Options<'a> {
    /// The page's text colour, for `currentColor`: (red, green, blue); None: black.
    pub text_color: Option<[u8; 3]>,
    /// Hands out local pictures; None: only pictures inside the source show.
    pub images: Option<Images<'a>>,
}

/// Why a source is no board, e.g. {line: Some(3), message: "expected 'g' tag, not 'svg'"}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// Line in the source, from 1.
    pub line: Option<u32>,
    /// What is wrong, for the agent that wrote it.
    pub message: String,
}

impl Error {
    /// An error about the whole source. Example: "too large" -> {line: None, …}.
    pub(crate) fn whole(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for Error {}

/// What one group of the parsed document stands for in the source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Mark {
    /// The element's own `id`: it is a layer.
    pub id: Option<String>,
    /// Its `<title>`: the hint under the pointer.
    pub title: Option<String>,
    /// `href` of the `<a>`.
    pub link: Option<String>,
}

/// A source made ready.
#[derive(Debug)]
pub(crate) struct Prepared {
    /// The repaired document with the marking groups.
    pub text: String,
    /// The marks, by the number in the group's `id`.
    pub marks: Vec<Mark>,
    /// Marks of groups that keep their own `id`, by it.
    pub by_id: HashMap<String, usize>,
    /// The board's own `<title>`.
    pub title: Option<String>,
    /// What will not show, e.g. "line 4: <foreignObject> is not drawn".
    pub notes: Vec<String>,
    /// Whether the source draws with the page's text colour.
    pub follows_theme: bool,
}

impl Prepared {
    /// The mark a group carries. Example: "svgboard:7" -> marks[7]; "card" -> that element's.
    pub fn mark(&self, id: &str) -> Option<&Mark> {
        let made = id.strip_prefix(MARK).and_then(|n| n.parse().ok());
        self.marks
            .get(made.or_else(|| self.by_id.get(id).copied())?)
    }
}

/// Check, repair and mark a source. Example: `<svg viewBox="0 0 9 9"><rect id="a" …/></svg>` -> the
/// same with a namespace and `<g id="svgboard:0">` around the rect, marks [{id: "a"}].
pub(crate) fn prepare(source: &str, options: &Options<'_>) -> Result<Prepared, Error> {
    if source.len() > MAX_SOURCE {
        let mb = MAX_SOURCE >> 20;
        return Err(Error::whole(format!("the source is larger than {mb} MB")));
    }
    let trimmed = source.trim_start_matches('\u{feff}').trim_start();
    let above = source[..source.len() - trimmed.len()].matches('\n').count() as u32;
    let text = with_units(&with_variables(&with_namespaces(&with_entities(trimmed))));
    let limits = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: (MAX_ELEMENTS * 8) as u32,
    };
    let document = roxmltree::Document::parse_with_options(&text, limits).map_err(|e| Error {
        line: Some(e.pos().row + above),
        message: e.to_string(),
    })?;
    let root = document.root_element();
    if !root.has_tag_name((SVG_NS, "svg")) {
        return Err(Error::whole(format!(
            "the root element must be <svg>, not <{}>",
            root.tag_name().name()
        )));
    }
    let mut marker = Marker {
        document: &document,
        above,
        marks: Vec::new(),
        by_id: HashMap::new(),
        inserts: Vec::new(),
        not_drawn: Vec::new(),
        notes: Vec::new(),
    };
    marker.limits(root)?;
    marker.references(root);
    let color = options.text_color.unwrap_or_default();
    let at = root.range().start + 1 + tag_length(&text[root.range().start + 1..]);
    // A board that gives itself its text colour was drawn for a background of its own: paper.
    let own_color = root.attribute("color").is_some();
    if !own_color {
        let [r, g, b] = color;
        let attribute = format!(" color=\"#{r:02x}{g:02x}{b:02x}\"");
        marker.inserts.push((at, attribute));
    }
    let styled = |node: Node<'_, '_>| node.is_text() && node.text().is_some_and(names_theme);
    let follows_theme = !own_color
        && document
            .descendants()
            .any(|node| styled(node) || node.attributes().any(|a| names_theme(a.value())));
    if follows_theme {
        marker.default_ink(root, at);
    }
    if let Some(side) = other_side(root) {
        marker.inserts.push((at, side));
    }
    for child in root.children() {
        marker.walk(child, true);
    }
    marker.say_not_drawn();
    marker.split_lines(root, fonts::stopper());
    let Marker {
        marks,
        by_id,
        mut inserts,
        notes,
        ..
    } = marker;
    inserts.sort_by_key(|(at, _)| *at);
    let mut marked = String::with_capacity(text.len() + inserts.len() * 32);
    let mut done = 0;
    for (at, insert) in &inserts {
        marked.push_str(&text[done..*at]);
        marked.push_str(insert);
        done = *at;
    }
    marked.push_str(&text[done..]);
    Ok(Prepared {
        text: loosened(&marked),
        marks,
        by_id,
        title: title_of(root),
        notes,
        follows_theme,
    })
}

/// The side a root element leaves out, in the shape of its viewBox, as a browser takes it. Example:
/// width="600" viewBox="0 0 300 200" -> ` height="400"`.
fn other_side(root: Node<'_, '_>) -> Option<String> {
    let mut shape = root
        .attribute("viewBox")?
        .split([' ', ','])
        .filter(|n| !n.is_empty());
    let (wide, high): (f32, f32) = (shape.nth(2)?.parse().ok()?, shape.next()?.parse().ok()?);
    let side = |name| {
        root.attribute(name)
            .map(|n| n.trim().trim_end_matches("px").parse::<f32>())
    };
    match (side("width"), side("height")) {
        (Some(Ok(width)), None) => Some(format!(" height=\"{}\"", width * high / wide)),
        (None, Some(Ok(height))) => Some(format!(" width=\"{}\"", height * wide / high)),
        _ => None,
    }
}

/// Whether a value draws with the page's text colour, e.g. "currentColor" in any case.
fn names_theme(value: &str) -> bool {
    value.to_ascii_lowercase().contains("currentcolor")
}

/// The walk that finds what gets a group and what will not show.
struct Marker<'a, 'input> {
    /// The repaired source, parsed.
    document: &'a roxmltree::Document<'input>,
    /// Lines cut off above the document.
    above: u32,
    /// Marks found so far.
    marks: Vec<Mark>,
    /// Marks of elements that keep their `id`.
    by_id: HashMap<String, usize>,
    /// Text to put in: (byte position, text).
    inserts: Vec<(usize, String)>,
    /// Elements that are not drawn: (name, first line, how many).
    not_drawn: Vec<(String, u32, usize)>,
    /// Notes so far.
    notes: Vec<String>,
}

impl Marker<'_, '_> {
    /// On the page's own background, what says no colour takes the page's text colour instead of black,
    /// which nobody would see on a dark page. `at` is where the root's attributes begin. A mask still
    /// starts from black, which hides. Example: `<text>A</text>` beside a `currentColor` line -> light on
    /// dark.
    fn default_ink(&mut self, root: Node<'_, '_>, at: usize) {
        if root.attribute("fill").is_none() {
            self.inserts.push((at, " fill=\"currentColor\"".to_owned()));
        }
        let masks = root
            .descendants()
            .filter(|node| node.has_tag_name((SVG_NS, "mask")) && node.attribute("fill").is_none());
        for mask in masks {
            let start = mask.range().start + 1;
            let name = tag_length(&self.document.input_text()[start..]);
            self.inserts
                .push((start + name, " fill=\"#000\"".to_owned()));
        }
    }

    /// The line of a node in the source as it was given, from 1.
    fn line(&self, node: Node<'_, '_>) -> u32 {
        self.document.text_pos_at(node.range().start).row + self.above
    }

    /// Refuse a document that would take too long: too deep, or too many elements after `<use>`.
    /// Example: ten nested groups that each `<use>` the one before ten times -> Err.
    fn limits(&self, root: Node<'_, '_>) -> Result<(), Error> {
        let ids: HashMap<&str, Node<'_, '_>> = root
            .descendants()
            .filter_map(|node| Some((node.attribute("id")?, node)))
            .collect();
        let mut sizes: HashMap<roxmltree::NodeId, Option<usize>> = HashMap::new();
        let size = self.expanded(root, &ids, &mut sizes, 0)?;
        if size > MAX_ELEMENTS {
            return Err(Error::whole(format!(
                "the board has {size} elements with every <use> expanded; at most {MAX_ELEMENTS} are drawn"
            )));
        }
        Ok(())
    }

    /// Elements of `node` with what its `<use>`s bring in; `sizes` remembers the ones counted, None for
    /// those being counted.
    fn expanded(
        &self,
        node: Node<'_, '_>,
        ids: &HashMap<&str, Node<'_, '_>>,
        sizes: &mut HashMap<roxmltree::NodeId, Option<usize>>,
        depth: usize,
    ) -> Result<usize, Error> {
        if depth > MAX_DEPTH {
            return Err(Error {
                line: Some(self.line(node)),
                message: format!("elements are nested deeper than {MAX_DEPTH}"),
            });
        }
        match sizes.get(&node.id()) {
            Some(Some(size)) => return Ok(*size),
            Some(None) => {
                return Err(Error {
                    line: Some(self.line(node)),
                    message: "a <use> in this element draws the element itself".to_owned(),
                });
            }
            None => sizes.insert(node.id(), None),
        };
        let mut size = 1usize;
        for child in node.children().filter(Node::is_element) {
            size = size.saturating_add(self.expanded(child, ids, sizes, depth + 1)?);
        }
        if node.tag_name().name() == "use"
            && let Some(target) = href(node).and_then(|href| ids.get(href.strip_prefix('#')?))
        {
            size = size.saturating_add(self.expanded(*target, ids, sizes, depth + 1)?);
        }
        sizes.insert(node.id(), Some(size));
        Ok(size)
    }

    /// Note references to an `id` nobody has: the element that names it may not be drawn at all.
    /// Example: fill="url(#sky)" without such a gradient -> "line 3: nothing has the id "sky"…".
    fn references(&mut self, root: Node<'_, '_>) {
        let ids: std::collections::HashSet<&str> = root
            .descendants()
            .filter_map(|n| n.attribute("id"))
            .collect();
        let mut told = std::collections::HashSet::new();
        for node in root.descendants().filter(Node::is_element) {
            for attribute in node.attributes() {
                let value = attribute.value();
                let named = match attribute.name() {
                    "href" if node.tag_name().name() != "a" => value.strip_prefix('#'),
                    _ => value
                        .split_once("url(")
                        .and_then(|(_, rest)| rest.split_once(')'))
                        .and_then(|(id, _)| id.trim_matches(['"', '\'', ' ']).strip_prefix('#')),
                };
                let Some(id) = named.filter(|id| !ids.contains(id)) else {
                    continue;
                };
                if told.insert(id.to_owned()) {
                    let (line, name) = (self.line(node), node.tag_name().name());
                    self.notes.push(format!(
                        "line {line}: nothing has the id \"{id}\" that <{name}> refers to"
                    ));
                }
            }
        }
    }

    /// Visit an element of the picture and give it its group. `wraps`: a group may stand here.
    fn walk(&mut self, node: Node<'_, '_>, wraps: bool) {
        if !node.is_element() {
            return;
        }
        let name = node.tag_name().name();
        if node.tag_name().namespace() != Some(SVG_NS) {
            // Metadata of drawing programs; HTML is only inside <foreignObject>.
            return;
        }
        let kind = kind_of(name);
        if kind == Kind::NotDrawn {
            let line = self.line(node);
            match self.not_drawn.iter_mut().find(|(known, ..)| known == name) {
                Some((.., count)) => *count += 1,
                None => self.not_drawn.push((name.to_owned(), line, 1)),
            }
            return;
        }
        if kind == Kind::Unseen {
            return;
        }
        for child in node.children() {
            if child.is_element() && kind_of(child.tag_name().name()) == Kind::NotDrawn {
                // Counted here for shapes, whose children are not walked.
                if kind != Kind::Group {
                    self.walk(child, false);
                }
            }
        }
        let mut link = (name == "a").then(|| href(node)).flatten();
        if link.take_if(|link| runs(link)).is_some() {
            let line = self.line(node);
            self.notes.push(format!(
                "line {line}: a link that runs something is left out"
            ));
        }
        let mark = Mark {
            id: node.attribute("id").map(str::to_owned),
            title: title_of(node),
            link: link.map(str::to_owned),
        };
        let empty = mark == Mark::default();
        match kind {
            Kind::Group => {
                if !empty {
                    let number = self.marks.len();
                    match &mark.id {
                        Some(id) => {
                            self.by_id.entry(id.clone()).or_insert(number);
                        }
                        None => {
                            let text = self.document.input_text();
                            let start = node.range().start + 1;
                            let at = start + tag_length(&text[start..]);
                            self.inserts.push((at, format!(" id=\"{MARK}{number}\"")));
                        }
                    }
                    self.marks.push(mark);
                }
                // `<switch>` shows its first fitting child: a group would always fit.
                for child in node.children() {
                    self.walk(child, wraps && name != "switch" && name != "use");
                }
            }
            Kind::Shape if wraps && (!empty || may_be_level(name)) => {
                let number = self.marks.len();
                self.marks.push(mark);
                let range = node.range();
                // For `:first-child` in a style sheet a later one stays a later one.
                let later = node.prev_sibling_element().is_some();
                let before = if later { "<desc/>" } else { "" };
                self.inserts
                    .push((range.start, format!("<g id=\"{MARK}{number}\">{before}")));
                self.inserts.push((range.end, "</g>".to_owned()));
            }
            _ => {}
        }
    }

    /// Name the face of each run in lines that mix plain letters with Chinese or emoji, and end each
    /// piece with `stopper`. Example: `<text>✅ 3</text>` ->
    /// `<text><a style="font-family:svgboard-emoji">✅</a> 3<a style="font-size:0.01px…">ŧ</a></text>`.
    fn split_lines(&mut self, root: Node<'_, '_>, stopper: Option<char>) {
        let source = self.document.input_text();
        let texts = root
            .descendants()
            .filter(|node| node.has_tag_name((SVG_NS, "text")));
        for text in texts {
            let pieces = text.descendants().filter(Node::is_text);
            let words: String = pieces.clone().filter_map(|piece| piece.text()).collect();
            let runs = runs_of(words.trim());
            if !runs.iter().any(|(_, _, run)| *run == Run::Plain) || runs.len() < 2 {
                continue;
            }
            for piece in pieces {
                let start = piece.range().start;
                let raw = source[piece.range()].trim_end();
                if raw.is_empty() || source[..start].ends_with("[CDATA[") {
                    continue;
                }
                let families = families_at(piece);
                for (from, to, run) in runs_of(raw) {
                    let family = match run {
                        Run::Plain => continue,
                        Run::Emoji => fonts::EMOJI.to_owned(),
                        Run::Wide => format!("{},{families}", fonts::WIDE),
                    };
                    self.inserts
                        .push((start + from, format!("<a style=\"font-family:{family}\">")));
                    self.inserts.push((start + to, "</a>".to_owned()));
                }
                if let Some(stopper) = stopper {
                    self.inserts.push((
                        start + raw.len(),
                        format!(
                            "<a style=\"font-size:0.01px;letter-spacing:0;fill:none;\
                             stroke:none\">{stopper}</a>"
                        ),
                    ));
                }
            }
        }
    }

    /// One note for each kind of element that is not drawn. Example: three <animate> -> "line 5:
    /// <animate> is not drawn (3 times): …".
    fn say_not_drawn(&mut self) {
        for (name, line, count) in std::mem::take(&mut self.not_drawn) {
            let instead = match name.as_str() {
                "foreignObject" => ": write <text> with one <tspan> for each line",
                "script" => ": nothing in a board runs",
                "animate" | "animateTransform" | "animateMotion" | "set" => {
                    ": send the next picture with the same ids instead, it moves there"
                }
                _ => "",
            };
            let mut note = format!("line {line}: <{name}> is not drawn");
            if count > 1 {
                let _ = write!(note, " ({count} times)");
            }
            note.push_str(instead);
            self.notes.push(note);
        }
    }
}

/// Which face draws a run of characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    /// The one the source names.
    Plain,
    /// The Chinese one: Chinese, Japanese, Korean, arrows and symbols.
    Wide,
    /// The emoji one.
    Emoji,
}

/// The runs of a text by bytes. Example: "✅ 3 份" -> [(0, 3, Emoji), (3, 6, Plain), (6, 9, Wide)].
fn runs_of(text: &str) -> Vec<(usize, usize, Run)> {
    let mut runs: Vec<(usize, usize, Run)> = Vec::new();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let after = text[end..].chars().next();
        let last = runs.last().map(|(_, _, run)| *run);
        let joins = matches!(
            c as u32,
            0x200d | 0x20e3 | 0xfe0e | 0xfe0f | 0xe0020..=0xe007f
        );
        let run = match last {
            // Marks belong to the sign before them.
            Some(last) if joins => last,
            _ if after == Some('\u{fe0f}') || is_emoji(c) => Run::Emoji,
            _ if is_wide(c) => Run::Wide,
            _ => Run::Plain,
        };
        match runs.last_mut() {
            Some((_, to, last)) if *last == run => *to = end,
            _ => runs.push((at, end, run)),
        }
    }
    runs
}

/// Whether a character is a coloured picture by itself. Example: '✅', '🚀' -> true; '✓', '★' -> false.
fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x231a..=0x231b | 0x23e9..=0x23ec | 0x23f0 | 0x23f3 | 0x25fd..=0x25fe | 0x2614..=0x2615
        | 0x2648..=0x2653 | 0x267f | 0x2693 | 0x26a1 | 0x26aa..=0x26ab | 0x26bd..=0x26be
        | 0x26c4..=0x26c5 | 0x26ce | 0x26d4 | 0x26ea | 0x26f2..=0x26f3 | 0x26f5 | 0x26fa | 0x26fd
        | 0x2705 | 0x270a..=0x270b | 0x2728 | 0x274c | 0x274e | 0x2753..=0x2755 | 0x2757
        | 0x2795..=0x2797 | 0x27b0 | 0x27bf | 0x2b1b..=0x2b1c | 0x2b50 | 0x2b55
        | 0x1f000..=0x1f0ff | 0x1f18e | 0x1f191..=0x1f19a | 0x1f1e6..=0x1f1ff | 0x1f200..=0x1faff)
}

/// Whether a character is drawn by a Chinese face. Example: '中', '，', '→' -> true; 'a', '3' -> false.
fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x2190..=0x2bff | 0x2e80..=0xa4cf | 0xac00..=0xd7af | 0xf900..=0xfaff
        | 0xfe30..=0xfe4f | 0xff00..=0xffef | 0x20000..=0x3ffff)
}

/// The font families written on the nearest element around a text, fit for a `style` attribute; empty
/// when only a style sheet names them. Example: `<g font-family='Georgia, "Songti SC"'>` ->
/// "Georgia, 'Songti SC'".
fn families_at(node: Node<'_, '_>) -> String {
    let named = node.ancestors().find_map(|node| {
        let style = node.attribute("style").unwrap_or_default();
        let declared = style
            .split(';')
            .find_map(|one| one.split_once("font-family:"));
        declared
            .map(|(_, families)| families)
            .or_else(|| node.attribute("font-family"))
    });
    let clean = named.unwrap_or_default().trim().replace('"', "'");
    clean.replace(['<', '&', ';'], "")
}

/// What an element is for the walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Holds drawn elements and can carry a mark itself.
    Group,
    /// Drawn by itself.
    Shape,
    /// Only used by others, or words about the picture.
    Unseen,
    /// The author expects to see it and will not.
    NotDrawn,
}

/// What an element is. Example: "g" -> Group; "rect" -> Shape; "defs" -> Unseen; "script" -> NotDrawn.
fn kind_of(name: &str) -> Kind {
    match name {
        "svg" | "g" | "a" | "use" | "switch" => Kind::Group,
        "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "text"
        | "image" => Kind::Shape,
        "defs" | "symbol" | "clipPath" | "mask" | "pattern" | "marker" | "linearGradient"
        | "radialGradient" | "filter" | "style" | "title" | "desc" | "metadata" | "view" => {
            Kind::Unseen
        }
        "tspan" | "textPath" | "tref" => Kind::Unseen,
        _ => Kind::NotDrawn,
    }
}

/// Whether a shape can have no height or no width, e.g. a level line.
fn may_be_level(name: &str) -> bool {
    matches!(name, "line" | "path" | "polyline" | "polygon")
}

/// The words of an element's own `<title>`, e.g. `<rect><title> CPU </title></rect>` -> Some("CPU").
fn title_of(node: Node<'_, '_>) -> Option<String> {
    let title = node
        .children()
        .find(|child| child.has_tag_name((SVG_NS, "title")))?;
    let text = title.text()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// `href`, old spelling included.
fn href<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attribute("href")
        .or_else(|| node.attribute((XLINK_NS, "href")))
}

/// Bytes of a tag's name. Example: `rect x="1"/>` -> 4.
fn tag_length(tag: &str) -> usize {
    tag.find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(tag.len())
}

/// Named HTML entities XML does not know.
const ENTITIES: [(&str, &str); 18] = [
    ("nbsp", "\u{a0}"),
    ("copy", "©"),
    ("reg", "®"),
    ("deg", "°"),
    ("middot", "·"),
    ("bull", "•"),
    ("hellip", "…"),
    ("mdash", "—"),
    ("ndash", "–"),
    ("times", "×"),
    ("divide", "÷"),
    ("larr", "←"),
    ("rarr", "→"),
    ("uarr", "↑"),
    ("darr", "↓"),
    ("le", "≤"),
    ("ge", "≥"),
    ("ne", "≠"),
];

/// Make each `&` one XML reads; comments and CDATA stay. Example: `R&D &rarr; &lt;` -> `R&amp;D → &lt;`.
fn with_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(at) = rest.find(['&', '<']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let closing = [("<!--", "-->"), ("<![CDATA[", "]]>")];
        let raw = closing.iter().find(|(open, _)| rest.starts_with(open));
        if let Some((_, close)) = raw {
            let end = rest.find(close).map_or(rest.len(), |end| end + close.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if rest.starts_with('<') {
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        let name = rest[1..].split_once(';').map(|(name, _)| name);
        let known = name.and_then(|name| ENTITIES.iter().find(|(entity, _)| *entity == name));
        let xml = |name: &str| {
            matches!(name, "amp" | "lt" | "gt" | "quot" | "apos")
                || name.strip_prefix('#').is_some_and(|code| {
                    !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric())
                })
                || text.contains("<!ENTITY")
        };
        match (known, name) {
            (Some((entity, sign)), _) => {
                out.push_str(sign);
                rest = &rest[entity.len() + 2..];
            }
            (None, Some(name)) if xml(name) => {
                out.push('&');
                rest = &rest[1..];
            }
            _ => {
                out.push_str("&amp;");
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Add the namespaces the root element lacks. Example: `<svg width="9">` ->
/// `<svg xmlns="http://www.w3.org/2000/svg" width="9">`.
fn with_namespaces(text: &str) -> String {
    let mut from = 0;
    // The root's tag, past a prolog and comments.
    let root = loop {
        let Some(at) = text[from..].find('<').map(|at| from + at) else {
            return text.to_owned();
        };
        let rest = &text[at..];
        let close = match rest {
            _ if rest.starts_with("<!--") => "-->",
            _ if rest.starts_with("<?") || rest.starts_with("<!") => ">",
            _ => break at,
        };
        let Some(end) = rest.find(close) else {
            return text.to_owned();
        };
        from = at + end + close.len();
    };
    let tag = &text[root..text[root..].find('>').map_or(text.len(), |end| root + end)];
    let mut add = String::new();
    if !tag.contains("xmlns=") {
        let _ = write!(add, " xmlns=\"{SVG_NS}\"");
    }
    if text.contains("xlink:") && !tag.contains("xmlns:xlink") {
        let _ = write!(add, " xmlns:xlink=\"{XLINK_NS}\"");
    }
    let at = root + 1 + tag_length(&text[root + 1..]);
    format!("{}{add}{}", &text[..at], &text[at..])
}

/// Put the values of CSS variables where they are used, the last definition for all. Example:
/// `--c: red` somewhere and `var(--c)`, `var(--d, blue)` -> `red`, `blue`.
fn with_variables(text: &str) -> String {
    if !text.contains("var(") {
        return text.to_owned();
    }
    let mut values: HashMap<&str, &str> = HashMap::new();
    let mut rest = text;
    while let Some(at) = rest.find("--") {
        let before = rest[..at].chars().next_back();
        rest = &rest[at..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        rest = after;
        let Some(value) = after.trim_start().strip_prefix(':') else {
            continue;
        };
        if before == Some('(') || name.len() < 3 {
            continue;
        }
        let end = value.find([';', '}', '"', '<']).unwrap_or(value.len());
        values.insert(name, value[..end].trim());
    }
    let mut text = text.to_owned();
    // A value may name another variable; a loop ends at some depth.
    for _ in 0..4 {
        if !text.contains("var(") {
            break;
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find("var(") {
            out.push_str(&rest[..at]);
            let inside = &rest[at + 4..];
            let mut depth = 1;
            let close = inside.find(|c| {
                depth += i32::from(c == '(') - i32::from(c == ')');
                depth == 0
            });
            let Some(close) = close else {
                rest = &rest[at..];
                break;
            };
            let (name, other) = match inside[..close].split_once(',') {
                Some((name, other)) => (name.trim(), other.trim()),
                None => (inside[..close].trim(), "none"),
            };
            out.push_str(values.get(name).copied().unwrap_or(other));
            rest = &inside[close + 1..];
        }
        out.push_str(rest);
        text = out;
    }
    text
}

/// Drop `px` and `deg` inside a CSS `transform:`, which the parser reads without units. Example:
/// `transform: translate(10px, 5px) rotate(45deg)` -> `transform: translate(10, 5) rotate(45)`.
fn with_units(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("transform:").map(|at| at + "transform:".len()) {
        out.push_str(&rest[..at]);
        let value = &rest[at..];
        let end = value
            .find([';', '}', '"', '\'', '<'])
            .unwrap_or(value.len());
        out.push_str(&value[..end].replace("px", "").replace("deg", ""));
        rest = &value[end..];
    }
    out.push_str(rest);
    out
}

/// Let `a > b` in style sheets reach over the groups put in here: the selector becomes `a b`.
/// Example: `<style>.card > rect {…}</style>` -> `.card   rect {…}`.
fn loosened(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("<style") {
        let Some(start) = rest[open..].find('>').map(|at| open + at + 1) else {
            break;
        };
        let end = rest[start..]
            .find("</style")
            .map_or(rest.len(), |at| start + at);
        out.push_str(&rest[..start]);
        let css = &rest[start..end];
        let raw = css.contains("<![CDATA[");
        let (mut depth, mut before) = (0i32, ' ');
        for c in css.chars() {
            depth += i32::from(c == '{') - i32::from(c == '}');
            // The end of a CDATA section has the same sign.
            let combinator = c == '>' && depth <= 0 && !(raw && before == ']');
            out.push(if combinator { ' ' } else { c });
            before = c;
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}
