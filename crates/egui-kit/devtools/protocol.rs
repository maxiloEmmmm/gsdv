//! Local inspection commands. Coordinates are logical points in the root viewport.
use serde::{Deserialize, Serialize};

/// One operation on a running egui viewport. Example: Find lists every visible matching response.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case")]
pub enum Command {
    /// List visible named control responses.
    List,
    /// Find a control by its exact accessible label or its displayed #hex ID.
    Find {
        /// Label or #hex ID.
        target: String,
    },
    /// Describe the currently focused widget.
    Focus,
    /// Move the pointer and inspect the widgets egui reports beneath it.
    Hit {
        /// Horizontal position in points.
        x: f32,
        /// Vertical position in points.
        y: f32,
    },
    /// Press and release the primary button over a unique matching control.
    Click {
        /// Label or #hex ID.
        target: String,
    },
    /// Press and release an egui key. Example: Escape.
    Key {
        /// Key name understood by egui.
        key: String,
    },
    /// Insert committed text into the focused editor.
    Text {
        /// Text supplied to the editor.
        text: String,
    },
    /// Capture the rendered viewport as a PNG.
    Screenshot,
    /// Observe egui passes for a wall-clock interval. Example: 5000 -> five seconds.
    Trace {
        /// Measurement window in milliseconds, also used by the client timeout.
        duration_ms: std::num::NonZeroU32,
    },
}
