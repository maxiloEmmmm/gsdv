//! flowchart / graph。

use crate::LayoutOptions;
use crate::diag::{Diagnostic, Error, Limits};
use crate::geom::Geometry;
use crate::metrics::Metrics;
use crate::source::Prepared;

/// 解析出的流程图。
#[derive(Debug, Clone, Default)]
pub struct Flowchart {}

/// 解析（`prepared.kind` 必须是 `Flowchart`）。
pub fn parse(
    prepared: &Prepared,
    _limits: &Limits,
    _warnings: &mut Vec<Diagnostic>,
) -> Result<Flowchart, Error> {
    Err(Error::at(
        prepared.header_line,
        1,
        "flowchart is not implemented yet",
    ))
}

/// 布局。
pub fn layout(
    _chart: &Flowchart,
    _metrics: &dyn Metrics,
    _options: &LayoutOptions,
) -> Result<Geometry, Error> {
    Ok(Geometry::default())
}
