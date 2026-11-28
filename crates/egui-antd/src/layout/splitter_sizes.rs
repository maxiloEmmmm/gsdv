use egui::{Response, Ui, vec2};

use super::{
    MultiSplitterOptions, SplitterOrientation, SplitterPanel, SplitterPanelCollapse,
    SplitterPresentation, draw_splitter_panels, normalize_panels,
};

/// A Splitter dimension expressed in logical points or a share of the container.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitterSize {
    /// Constant logical points. Example: `Points(100.0)`.
    Points(f32),
    /// Percentage of the current main-axis extent. Example: `Percent(25.0)`.
    Percent(f32),
}

impl SplitterSize {
    /// Convert a configured dimension into a fraction. Example: 100 points of 400 gives 0.25.
    fn fraction(self, extent: f32) -> Option<f32> {
        let value = match self {
            Self::Points(points) => points / extent,
            Self::Percent(percent) => percent / 100.0,
        };
        value.is_finite().then(|| value.max(0.0))
    }
}

/// Declarative panel settings for a Splitter with point and percentage sizing.
#[derive(Clone, Copy, Debug)]
pub struct SplitterSizedPanel {
    /// Controlled size. Supplying one makes the entire group controlled.
    pub size: Option<SplitterSize>,
    /// Initial uncontrolled size. Omitted panels share the remaining space.
    pub default_size: Option<SplitterSize>,
    /// Smallest size allowed during resizing. Omission uses zero.
    pub minimum: Option<SplitterSize>,
    /// Largest size allowed during resizing. Omission uses the container extent.
    pub maximum: Option<SplitterSize>,
    /// Whether the panel may be resized using its adjacent separators.
    pub resizable: bool,
    /// Edges from which this panel can be collapsed and restored.
    pub collapse: SplitterPanelCollapse,
}

impl Default for SplitterSizedPanel {
    /// Describe an automatic resizable panel. Example: two defaults split the extent equally.
    fn default() -> Self {
        Self {
            size: None,
            default_size: None,
            minimum: None,
            maximum: None,
            resizable: true,
            collapse: SplitterPanelCollapse::default(),
        }
    }
}

/// Draw a Splitter with mixed dimensions and Ant Design's controlled sizing behavior.
/// Example: a `Points(100.0)` sidebar and an omitted size fill the remaining space.
pub fn splitter_sized(
    ui: &mut Ui,
    specs: &[SplitterSizedPanel],
    height: f32,
    options: MultiSplitterOptions,
    presentation: SplitterPresentation<'_>,
    contents: impl FnMut(usize, &mut Ui),
) -> Response {
    let (id, rect) = ui.allocate_space(vec2(ui.available_width().max(1.0), height.max(1.0)));
    let extent = match options.orientation {
        SplitterOrientation::Horizontal => rect.width(),
        SplitterOrientation::Vertical => rect.height(),
    };
    let storage = id.with("sized panel dimensions");
    let controlled = specs.iter().any(|pane| pane.size.is_some());
    let declared = ui.data_mut(|data| {
        data.get_temp_mut_or_insert_with(storage, || {
            specs
                .iter()
                .map(|pane| pane.default_size)
                .collect::<Vec<_>>()
        })
        .clone()
    });
    let mut panels = resolve_sized_panels(specs, &declared, extent, controlled);
    let collapse: Vec<_> = specs.iter().map(|pane| pane.collapse).collect();
    let response = draw_splitter_panels(
        ui,
        id,
        rect,
        &mut panels,
        options,
        &collapse,
        presentation,
        false,
        controlled,
        contents,
    );
    // Ant stores the emitted point widths after the first uncontrolled resize.
    if response.changed() && !controlled {
        ui.data_mut(|data| {
            data.insert_temp(
                storage,
                panels
                    .into_iter()
                    .map(|panel| Some(SplitterSize::Points(panel.fraction * extent)))
                    .collect::<Vec<_>>(),
            );
        });
    }
    response
}

/// Allocate explicit and automatic sizes. Example: 100 points, up to 200 points, and the balance.
fn resolve_sized_panels(
    specs: &[SplitterSizedPanel],
    declared: &[Option<SplitterSize>],
    extent: f32,
    controlled: bool,
) -> Vec<SplitterPanel> {
    let mut automatic = Vec::new();
    let mut total = 0.0;
    let mut panels: Vec<_> = specs
        .iter()
        .enumerate()
        .map(|(index, pane)| {
            let size = if controlled {
                pane.size
            } else {
                declared.get(index).copied().flatten()
            };
            let fraction = size.and_then(|size| size.fraction(extent));
            if fraction.is_none() {
                automatic.push(index);
            }
            let fraction = fraction.unwrap_or(0.0);
            total += fraction;
            SplitterPanel {
                fraction,
                minimum: pane
                    .minimum
                    .and_then(|size| size.fraction(extent))
                    .unwrap_or(0.0),
                maximum: pane
                    .maximum
                    .and_then(|size| size.fraction(extent))
                    .unwrap_or(1.0),
                resizable: pane.resizable,
            }
        })
        .collect();
    if panels.is_empty() {
        return panels;
    }

    if automatic.is_empty() {
        if total != 1.0 {
            if total == 0.0 {
                let average = 1.0 / panels.len() as f32;
                panels.iter_mut().for_each(|pane| pane.fraction = average);
            } else {
                panels.iter_mut().for_each(|pane| pane.fraction /= total);
                let limits: Vec<_> = panels
                    .iter()
                    .map(|pane| {
                        if pane.fraction == 0.0 {
                            [0.0, 0.0]
                        } else {
                            [pane.minimum, pane.maximum]
                        }
                    })
                    .collect();
                if limits.iter().map(|limit| limit[0]).sum::<f32>() <= 1.0
                    && limits.iter().map(|limit| limit[1]).sum::<f32>() >= 1.0
                    && limits.iter().all(|limit| limit[0] <= limit[1])
                {
                    normalize_panels(&mut panels, &limits);
                }
            }
        }
    } else if total > 1.0 {
        panels.iter_mut().for_each(|pane| pane.fraction /= total);
    } else {
        let remaining = 1.0 - total;
        let average = remaining / automatic.len() as f32;
        if automatic
            .iter()
            .all(|&index| (panels[index].minimum..=panels[index].maximum).contains(&average))
        {
            for index in automatic {
                panels[index].fraction = average;
            }
        } else {
            let minimum_total: f32 = automatic.iter().map(|&index| panels[index].minimum).sum();
            let mut remaining = remaining - minimum_total;
            for index in automatic {
                let pane = &mut panels[index];
                // Ant allocates constrained automatic panels in declaration order.
                let extra = (pane.maximum - pane.minimum).min(remaining);
                pane.fraction = (pane.minimum + extra).max(0.0);
                remaining -= extra;
            }
        }
    }
    panels
}
