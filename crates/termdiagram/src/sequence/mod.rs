//! sequenceDiagram。

use crate::LayoutOptions;
use crate::diag::{Diagnostic, Error, Limits};
use crate::geom::Geometry;
use crate::metrics::Metrics;
use crate::source::Prepared;

/// 解析出的序列图。
#[derive(Debug, Clone, Default)]
pub struct Sequence {
    /// `title` 语句。
    pub title: Option<String>,
}

/// 解析（`prepared.kind` 必须是 `Sequence`）。
pub fn parse(
    prepared: &Prepared,
    _limits: &Limits,
    _warnings: &mut Vec<Diagnostic>,
) -> Result<Sequence, Error> {
    let _ = prepared;
    Err(Error::at(
        prepared.header_line,
        1,
        "sequenceDiagram is not implemented yet",
    ))
}

/// 布局。
pub fn layout(
    _seq: &Sequence,
    _metrics: &dyn Metrics,
    _options: &LayoutOptions,
) -> Result<Geometry, Error> {
    Ok(Geometry::default())
}
