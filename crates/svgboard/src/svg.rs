//! The board as a normalized document that a browser draws itself.
//!
//! It is written from what was parsed, not from the source, so both show the same reading of it: units
//! and styles are resolved, `<use>` is expanded, text is outlines from the same fonts. It holds only
//! shapes, paints and pictures as data: no script, handler, link or outside address, so it may stand
//! inline in a page.
//!
//! ```text
//! <svg viewBox="0 0 200 100" role="img" aria-label="Upload flow">
//!   <defs>…</defs>
//!   <g data-layer="0">…</g>                                       a run without an id
//!   <g data-layer="1" data-id="cpu" data-part="0" opacity="0.5" aria-label="CPU 40%">…</g>
//!   <g data-hits="">                                              hints and links, above all
//!     <path data-id="cpu" data-link="docs/cpu.md" fill="transparent" d="…"><title>CPU</title></path>
//!   </g>
//! </svg>
//! ```
//!
//! `data-layer` is the number a [`Step`](crate::Step) names. A frame's transform goes on that `<g>`
//! with `transform-origin: 0 0`; its numbers are board units, the viewBox's.
use crate::affine::Rect;
use crate::scene::{Drawn, Scene};
use resvg::usvg::roxmltree::{Document, Node};
use resvg::usvg::{Indent, WriteOptions};
use std::fmt::Write as _;

impl Scene {
    /// The document. `prefix` is put before every `id` in it, so that several boards in one page do not
    /// share gradients. Example: ("b7-") -> `<svg … data-prefix…><g data-layer="0">…`; ids "b7-…".
    pub fn to_svg(&self, prefix: &str) -> String {
        let options = WriteOptions {
            id_prefix: (!prefix.is_empty()).then(|| prefix.to_owned()),
            preserve_text: false,
            coordinates_precision: 4,
            transforms_precision: 8,
            use_single_quote: false,
            indent: Indent::None,
            attributes_indent: Indent::None,
        };
        let whole = self.tree.to_string(&options);
        // The parser wrote it, so it is read again without fail.
        let Ok(document) = Document::parse(&whole) else {
            return String::new();
        };
        let root = document.root_element();
        let mut out = String::with_capacity(whole.len() + self.layers.len() * 64);
        let (width, height) = (self.width, self.height);
        let _ = write!(
            out,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
             width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\" role=\"img\""
        );
        attribute(&mut out, "aria-label", self.title.as_deref());
        out.push('>');
        let defs = root.children().find(|node| node.has_tag_name_local("defs"));
        if let Some(defs) = defs {
            out.push_str(&whole[defs.range()]);
        }
        let drawn: Vec<Node<'_, '_>> = root
            .children()
            .filter(|node| node.is_element() && !node.has_tag_name_local("defs"))
            .collect();
        for (index, layer) in self.layers.iter().enumerate() {
            let _ = write!(out, "<g data-layer=\"{index}\"");
            if !layer.id.is_empty() {
                attribute(&mut out, "data-id", Some(&layer.id));
                let _ = write!(out, " data-part=\"{}\"", layer.part);
            }
            if layer.opacity < 1.0 {
                let _ = write!(out, " opacity=\"{}\"", layer.opacity);
            }
            let text = (!layer.text.is_empty()).then_some(layer.text.as_str());
            attribute(&mut out, "aria-label", text);
            out.push('>');
            for node in &layer.nodes {
                write_node(&mut out, &whole, &drawn, node);
            }
            out.push_str("</g>");
        }
        self.write_regions(&mut out);
        out.push_str("</svg>");
        out
    }

    /// Hints and links as clear areas above the picture.
    fn write_regions(&self, out: &mut String) {
        if self.regions.is_empty() {
            return;
        }
        out.push_str("<g data-hits=\"\">");
        for region in &self.regions {
            let Rect {
                x,
                y,
                width,
                height,
            } = region.area;
            out.push_str("<path fill=\"transparent\" pointer-events=\"all\"");
            attribute(out, "data-id", region.id.as_deref());
            attribute(out, "data-link", region.link.as_deref());
            let t = region.transform;
            let _ = write!(
                out,
                " transform=\"matrix({} {} {} {} {} {})\" d=\"M{x} {y}h{width}v{height}h-{width}z\">",
                t.a, t.b, t.c, t.d, t.e, t.f
            );
            if let Some(title) = &region.title {
                out.push_str("<title>");
                escape(out, title);
                out.push_str("</title>");
            }
            out.push_str("</path>");
        }
        out.push_str("</g>");
    }
}

/// Local names without their namespace.
trait Local {
    /// Whether an element has this name. Example: `<defs>` and "defs" -> true.
    fn has_tag_name_local(&self, name: &str) -> bool;
}

impl Local for Node<'_, '_> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}

/// Write one node as it stands on the board. The writer gives each node one element in the same order,
/// so the child numbers of the tree lead to it. `drawn` are the root's.
fn write_node(out: &mut String, whole: &str, drawn: &[Node<'_, '_>], node: &Drawn) {
    let Some((first, rest)) = node.path.split_first() else {
        return;
    };
    let mut element = drawn.get(*first).copied();
    for index in rest {
        element = element.and_then(|one| one.children().filter(Node::is_element).nth(*index));
    }
    let Some(element) = element else {
        return;
    };
    let t = node.parent;
    let source = &whole[element.range()];
    if t.is_identity() {
        return out.push_str(source);
    }
    let _ = write!(
        out,
        "<g transform=\"matrix({} {} {} {} {} {})\">{source}</g>",
        t.sx, t.ky, t.kx, t.sy, t.tx, t.ty
    );
}

/// Write ` name="value"` when there is a value.
fn attribute(out: &mut String, name: &str, value: Option<&str>) {
    let Some(value) = value else {
        return;
    };
    let _ = write!(out, " {name}=\"");
    escape(out, value);
    out.push('"');
}

/// Write words so that they are only words, in HTML too. Example: `a<b>"` -> `a&lt;b&gt;&quot;`.
fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' => out.push_str("&#10;"),
            c if (c as u32) < 0x20 && c != '\t' => {}
            c => out.push(c),
        }
    }
}
