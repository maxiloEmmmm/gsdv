//! A drawing board (```` ```svg ````) of a text: its source read, `file=` and pictures included, and
//! parsed by `svgboard`. The desktop, the web page and `chart-check` all read boards here.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use svgboard::{Options, Scene};
use termchart::source::{self, Dep, Origin};

/// Stands for the text of a board outside a document, so that its folder is the starting point.
const PANEL_FILE: &str = "live-panel.md";

/// Largest picture file a board may show.
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// Where the files of a board are looked up. Pictures never lead out of the workspace.
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// The Markdown file, for `file=`; None in a Live Panel, where the drawing stands in the text.
    pub document: Option<Origin>,
    /// The workspace, for pictures of a board outside a document.
    pub workspace: Option<PathBuf>,
}

/// What reading a board gave.
#[derive(Debug)]
pub struct Reading {
    /// The drawing, or why there is none.
    pub result: Result<Scene, svgboard::Error>,
    /// Files it was read from, also the missing ones: when one changes the board is read again.
    pub deps: Vec<Dep>,
}

/// The source of a board: what is in the fence, or its `file=`. Reads the disk. Example:
/// ("", "svg file=plan.svg") -> the file's text and the file; ("<svg/>", "svg") -> "<svg/>", no file.
pub fn source_of(
    text: &str,
    info: &str,
    place: &Place,
) -> (Result<String, svgboard::Error>, Vec<Dep>) {
    match source::resolve_file_block(text, info, place.document.as_ref()) {
        None => (Ok(text.to_owned()), Vec::new()),
        Some(read) => {
            let result = read.result.map_err(|message| svgboard::Error {
                line: None,
                message,
            });
            (result, read.deps)
        }
    }
}

/// Parse a board's `source`, with the pictures it names. Reads the disk and takes milliseconds: only
/// in the background. `text_color` is the page's, for `currentColor`. Example: `<svg …><image
/// href="a.png"/></svg>` in docs/x.md -> the drawing with docs/a.png in it.
pub fn read(source: &str, info: &str, place: &Place, text_color: [u8; 3]) -> Reading {
    let origin = image_origin(info, place);
    let deps = Mutex::new(Vec::new());
    let images = |href: &str| {
        let (bytes, read) = source::resolve_bytes(
            &unescaped(href),
            origin.as_ref(),
            MAX_IMAGE_BYTES,
            "picture",
        );
        deps.lock().unwrap_or_else(|e| e.into_inner()).extend(read);
        bytes.ok()
    };
    let result = Scene::parse(
        source,
        &Options {
            text_color: Some(text_color),
            images: Some(&images),
        },
    );
    Reading {
        result,
        deps: deps.into_inner().unwrap_or_else(|e| e.into_inner()),
    }
}

/// Where relative pictures are looked up: beside the document, else in the workspace, there in the
/// folder of the fence's `base=` ([`with_base`]). Example: "svg base=\"docs\"" in /w -> /w/docs.
fn image_origin(info: &str, place: &Place) -> Option<Origin> {
    if let Some(document) = &place.document {
        return Some(document.clone());
    }
    let workspace = place.workspace.clone()?;
    let folder = source::fence_attr(info, "base").unwrap_or_default();
    Some(Origin {
        file: workspace.join(folder).join(PANEL_FILE),
        workspace: Some(workspace),
    })
}

/// The info string of a document's board that is shown without its document, over the whole screen:
/// its pictures are still found. Example: ("svg", "/w/docs/a.md", "/w") -> `svg base="docs"`.
pub fn with_base(document: Option<&Path>, workspace: &Path) -> String {
    let folder = document
        .and_then(Path::parent)
        .and_then(|folder| folder.strip_prefix(workspace).ok())
        .map(|folder| folder.display().to_string())
        .filter(|folder| !folder.is_empty() && !folder.contains(['"', '`', '\n']));
    match folder {
        Some(folder) => format!("svg base=\"{folder}\""),
        None => "svg".to_owned(),
    }
}

/// A web address's `%20` and the like as written in a file name. Example: "my%20shot.png" ->
/// "my shot.png"; "100%.png" stays.
fn unescaped(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| bytes.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(hex.unwrap_or(bytes[at]));
        at += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| href.to_owned())
}

/// A message with the line of the file in place of the line in the board. Example: ("line 4:
/// <foreignObject> is not drawn", 10) -> "line 14: …"; without a line as it is.
pub fn at_file_line(message: &str, before: usize) -> String {
    let parts = message
        .strip_prefix("line ")
        .and_then(|rest| rest.split_once(": "))
        .and_then(|(line, rest)| Some((line.parse::<usize>().ok()?, rest)));
    match parts {
        Some((line, rest)) => format!("line {}: {rest}", line + before),
        None => message.to_owned(),
    }
}

#[cfg(test)]
#[path = "board_test.rs"]
mod tests;
