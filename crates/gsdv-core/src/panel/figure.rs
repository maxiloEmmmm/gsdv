//! A figure (chart, G6, Mermaid, drawing board, TikZ, Typst, formula, picture) on its own, for the full-screen view: one
//! fenced Markdown block. The view is a covering panel, so every kind is drawn by the renderer that
//! draws it in the text.
use super::protocol::ChartBlock;
use serde_json::Value;
use std::path::PathBuf;
use termchart::source::{self, Origin};

/// A figure the user clicked. Example: {info: "mermaid", source: "flowchart LR\n a-->b", document:
/// Some("/w/docs/a.md")}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure {
    /// The fence's info string, e.g. "chart file=charts/a.json".
    pub info: String,
    /// What is in the fence.
    pub source: String,
    /// The Markdown file it is in; files the figure names are looked up from there.
    pub document: Option<PathBuf>,
}

/// The `info` of a picture; its `source` is the file.
const IMAGE: &str = "image";

/// Characters a code fence is made of; the figure's own never has as many in a row.
const FENCE: &str = "``````";

impl Figure {
    /// A picture file on its own. Example: "/w/shot.png" -> {info: "image", source: "/w/shot.png"}.
    pub fn of_image(path: &std::path::Path) -> Self {
        Self {
            info: IMAGE.into(),
            source: path.display().to_string(),
            document: None,
        }
    }

    /// A panel's chart block with the rows it holds now. Example: a streaming chart -> its picture.
    pub fn of_chart<'a>(chart: &ChartBlock, rows: impl Iterator<Item = &'a Value>) -> Self {
        let mut spec = chart.spec.clone();
        let rows = Value::Array(rows.cloned().collect());
        if let Value::Object(spec) = &mut spec {
            // Rows stand in `data`, or in the `value` of an inline data object with transforms.
            match spec.get_mut("data") {
                Some(Value::Object(data)) if data.contains_key("value") => {
                    data.insert("value".into(), rows);
                }
                Some(Value::Object(_)) => {}
                _ => {
                    spec.insert("data".into(), rows);
                }
            }
        }
        Self {
            info: "chart".into(),
            source: spec.to_string(),
            document: None,
        }
    }

    /// The Markdown that draws the figure alone, with the files it names read into it. Reads the
    /// disk. Example: "mermaid file=d/a.mmd" -> "``````mermaid\nflowchart …\n``````"; a file that is
    /// not there -> the block as it is, which shows the reason.
    pub fn markdown(&self, workspace: PathBuf) -> String {
        if self.info == IMAGE {
            // In `<…>` a path may have spaces and brackets; these three would end or change it.
            let path = self.source.replace('\\', "\\\\");
            let path = path.replace('<', "\\<").replace('>', "\\>");
            return format!("![](<{path}>)\n");
        }
        // A board still names its pictures, which are looked up from the document's folder.
        let board = markdoc::svg::is_svg_fence(&self.info)
            .then(|| crate::board::with_base(self.document.as_deref(), &workspace));
        let origin = self.document.clone().map(|file| Origin {
            file,
            workspace: Some(workspace),
        });
        let kind = self.info.split_whitespace().next().unwrap_or_default();
        let kind = board.as_deref().unwrap_or(kind);
        let read = if crate::chart_block::is_chart_fence(&self.info) {
            let attrs = source::fence_attrs(&self.info);
            source::references_files(&self.source, &attrs)
                .then(|| source::resolve(&self.source, &attrs, origin.as_ref()))
        } else {
            source::resolve_file_block(&self.source, &self.info, origin.as_ref())
        };
        let (info, text) = match read.map(|read| read.result) {
            Some(Ok(text)) => (kind, text),
            Some(Err(_)) => (self.info.as_str(), self.source.clone()),
            None => (board.as_deref().unwrap_or(&self.info), self.source.clone()),
        };
        format!("{FENCE}{info}\n{}\n{FENCE}\n", text.trim_end_matches('\n'))
    }
}
