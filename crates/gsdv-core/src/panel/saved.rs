//! A panel as a file: everything a reader sees (blocks with the rows and lines they hold) plus what
//! the user set on it. The blocks are written in the panel protocol's own form, so reading one back
//! is one `layout` event and images and bound Markdown files load the usual way.

use super::model::{BlockBuffer, Lifecycle, Panel, PanelBlock};
use super::protocol::{self, BlockKind, PanelEvent, PanelLayout, ProtocolError, RunState};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Instant;

/// One panel on disk. Example: {id: "plan", title: "Plan", blocks: [{"type":"md","text":"# Plan"}]}.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPanel {
    /// Panel ID, e.g. "plan".
    pub id: String,
    /// In a document's file: the ID of the panel it was saved from, e.g. "plan"; files of an older
    /// gsdv have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Title, e.g. "Upload flow".
    pub title: String,
    /// Where the agent asked to show it.
    #[serde(default)]
    pub layout: PanelLayout,
    /// Where the user moved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_layout: Option<PanelLayout>,
    /// The share of the view the user dragged it to, e.g. 0.6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_split: Option<f32>,
    /// Folded away by the user.
    #[serde(default)]
    pub hidden: bool,
    /// How it ended; one whose producer still ran is saved as interrupted.
    pub lifecycle: Lifecycle,
    /// Last reported state, e.g. (Failed, Some("2 tests")).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<(RunState, Option<String>)>,
    /// Running time so far in milliseconds.
    #[serde(default)]
    pub elapsed_ms: u64,
    /// The terminal that wrote it, e.g. "agent:n1"; the web shows an agent its own panels by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    /// Blocks as panel protocol objects.
    pub blocks: Vec<Value>,
}

/// The panels of one workspace as read from disk, in tab order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedPanels {
    /// The panels.
    pub panels: Vec<SavedPanel>,
    /// ID of the one in front, e.g. Some("plan").
    pub active: Option<String>,
}

impl SavedPanel {
    /// Take `panel` as it is at `now`. Example: a running `gsdv watch` panel -> its last picture,
    /// Interrupted.
    pub fn of(panel: &Panel, now: Instant) -> Self {
        Self {
            id: panel.id.clone(),
            from: None,
            title: panel.title.clone(),
            layout: panel.agent_layout,
            user_layout: panel.user_layout,
            user_split: panel.user_split,
            hidden: panel.hidden,
            lifecycle: match panel.lifecycle {
                Lifecycle::Live if panel.finished() => Lifecycle::Ended,
                Lifecycle::Live => Lifecycle::Interrupted,
                other => other,
            },
            status: panel.status.clone(),
            elapsed_ms: panel.elapsed(now).as_millis() as u64,
            terminal: panel.terminal.clone(),
            blocks: panel.blocks.iter().map(block_value).collect(),
        }
    }

    /// The file of `panel` for a document: on its own, so another machine shows the same. Bound
    /// Markdown files and images are taken in, who wrote it and where the user had it are left
    /// out. Reads the disk. Example: ("plan", "0b8e…") -> JSON of panel "panel:0b8e…".
    pub fn for_document(panel: &Panel, uuid: &str) -> Result<Vec<u8>, String> {
        let mut saved = Self::of(panel, Instant::now());
        // Saved again from the copy a reference opened, it is still the first one's.
        saved.from = Some(saved.id).filter(|id| !id.starts_with(super::refs::MARK));
        saved.id = format!("{}{uuid}", super::refs::MARK);
        (saved.user_layout, saved.user_split) = (None, None);
        saved.hidden = false;
        saved.terminal = None;
        for (value, block) in saved.blocks.iter_mut().zip(&panel.blocks) {
            take_in(value, block)?;
        }
        serde_json::to_vec_pretty(&saved).map_err(|error| error.to_string())
    }

    /// The event that builds it again. Example: SavedPanel "plan" -> layout of panel "plan".
    pub fn event(&self) -> Result<PanelEvent, ProtocolError> {
        protocol::parse_event(&json!({
            "op": "layout", "panel": self.id, "title": self.title,
            "layout": self.layout.as_str(), "blocks": self.blocks,
        }))
    }
}

/// Replace the files a block shows by their content, also in its children. Example: an image
/// block {"path": "/w/a.png"} -> {"data": "data:image/png;base64,…"}.
fn take_in(value: &mut Value, block: &PanelBlock) -> Result<(), String> {
    use base64::Engine;
    match &block.kind {
        BlockKind::Md(md) => {
            if let Some(path) = &md.file {
                let text = match &block.file_text {
                    Some(text) => text.clone(),
                    None => std::fs::read_to_string(path)
                        .map_err(|error| format!("{}: {error}", path.display()))?,
                };
                value["text"] = text.into();
                value.as_object_mut().map(|block| block.remove("file"));
            }
        }
        BlockKind::Image(image) => {
            if let Some(path) = &image.path {
                let limit = crate::workspace::local_image::MAX_IMAGE_BYTES;
                let (bytes, _) =
                    crate::workspace::local_image::read_regular_file_bounded(path, limit)
                        .map_err(|error| format!("{}: {error}", path.display()))?;
                let kind = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("png");
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                value["data"] = format!("data:image/{kind};base64,{data}").into();
                value.as_object_mut().map(|block| block.remove("path"));
            }
        }
        _ => {}
    }
    let children = value.get_mut("children").and_then(Value::as_array_mut);
    for (value, block) in children.into_iter().flatten().zip(&block.children) {
        take_in(value, block)?;
    }
    Ok(())
}

/// A block as the protocol writes it, with the rows or lines it holds now. Example: a log block
/// with two lines -> {"type": "log", "lines": 200, "text": "a\nb"}.
fn block_value(block: &PanelBlock) -> Value {
    let mut value = block.kind.props();
    value.insert("type".into(), block.kind.type_name().into());
    if let Some(id) = &block.id {
        value.insert("id".into(), id.as_str().into());
    }
    if let Some(width) = block.width {
        value.insert("width".into(), width.into());
    }
    if block.fit {
        value.insert("autoFit".into(), true.into());
    }
    if block.kind.is_container() {
        let children = block.children.iter().map(block_value).collect();
        value.insert("children".into(), Value::Array(children));
    }
    match &block.buffer {
        BlockBuffer::None => {}
        BlockBuffer::Log(lines) => {
            let lines = lines.iter().map(|line| line.as_str().into()).collect();
            value.insert("text".into(), Value::Array(lines));
        }
        BlockBuffer::Chart(chart) => {
            let rows = chart.rows.iter().cloned().collect();
            value.insert("data".into(), Value::Array(rows));
        }
        BlockBuffer::Table(rows) => {
            value.insert("rows".into(), json!(rows));
        }
    }
    Value::Object(value)
}
