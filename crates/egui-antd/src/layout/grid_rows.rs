use egui::{
    Align, Id, Layout, Rect, Response, Sense, Ui, UiBuilder, UiStackInfo, Vec2, pos2, vec2,
};

use super::{
    FlexItem, GridBreakpoint, GridColumn, GridJustify, flex_items::flex_main_sizes_with_minimums,
    grid_justification, nonnegative,
};

/// Width of a Grid column. Example: Fixed(100.0) reserves 100 points before gutters.
#[derive(Clone, Copy, Debug, Default)]
pub enum GridColumnWidth {
    /// Use the column's span out of 24 slots.
    #[default]
    Span,
    /// Reserve a fixed width in points before applying the gutter.
    Fixed(f32),
    /// Reserve a fraction of the row. Example: Fraction(0.4) uses 40%.
    Fraction(f32),
    /// Apply grow and shrink factors to an explicit base width.
    Flex {
        /// Base width in points before flexing. Use zero for proportional distribution.
        basis: f32,
        /// Relative share of extra width.
        grow: f32,
        /// Relative amount by which the base can shrink.
        shrink: f32,
    },
    /// Measure the natural width, then grow and shrink as needed. Equivalent to `1 1 auto`.
    Auto,
    /// Measure the natural width and preserve it. Equivalent to `0 0 auto`.
    None,
    /// Use Ant's numeric shorthand. Example: Proportional(2.0) means `2 2 auto`.
    Proportional(f32),
    /// Use the explicitly selected content-derived flex basis.
    Intrinsic {
        /// Contents determine the basis before flexing.
        basis: GridIntrinsicWidth,
        /// Relative share of extra width.
        grow: f32,
        /// Relative amount by which the basis can shrink.
        shrink: f32,
    },
}

/// Content-derived size of a Grid column. Example: a label's MinContent size is its longest unbreakable segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridIntrinsicWidth {
    /// Measure the widest line before soft wrapping.
    MaxContent,
    /// Measure the narrowest layout the contents can occupy.
    MinContent,
}

/// Size and place a column, with optional breakpoint-specific widths.
#[derive(Clone, Copy, Debug, Default)]
pub struct GridColumnConfig<'a> {
    /// Span, offset, visual order and post-layout shift. A span of zero hides the column.
    pub placement: GridColumn,
    /// Width at the narrowest breakpoint.
    pub width: GridColumnWidth,
    /// Width overrides use the largest matching viewport breakpoint.
    pub responsive: &'a [(GridBreakpoint, GridColumnWidth)],
}

/// Vertical alignment within each wrapped line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridAlign {
    /// Place each column at the top of the line.
    #[default]
    Top,
    /// Center shorter columns relative to the tallest one.
    Middle,
    /// Align the bottom edges.
    Bottom,
    /// Give each column the line's full height for its internal layout.
    Stretch,
}

/// Geometry of a Grid row whose height can follow the children.
#[derive(Clone, Copy, Debug)]
pub struct GridRowConfig {
    /// Horizontal column gutters and vertical gaps between lines.
    pub gutter: Vec2,
    /// Distribute unallocated width within each line.
    pub justify: GridJustify,
    /// Align columns to the tallest content in their line.
    pub align: GridAlign,
    /// Start another line when the base widths no longer fit.
    pub wrap: bool,
    /// Optional minimum height for each occupied line.
    pub min_row_height: f32,
}

impl Default for GridRowConfig {
    /// Wrap with top alignment and automatic height.
    fn default() -> Self {
        Self {
            gutter: Vec2::ZERO,
            justify: GridJustify::Start,
            align: GridAlign::Top,
            wrap: true,
            min_row_height: 0.0,
        }
    }
}

/// Column information after sizing and before drawing the child UI.
#[derive(Clone, Copy)]
struct Column {
    /// Index in the caller's original list.
    index: usize,
    /// Current horizontal flex factors.
    item: FlexItem,
    /// Minimum track width while flexing.
    min_width: f32,
    /// Blank space preceding the column.
    offset: f32,
    /// Visual shift after packing.
    shift: f32,
}

/// Draw a responsive Grid with measured lines. Example: Fixed(100) and Flex { basis: 0, grow: 1, shrink: 1 } fill a row.
/// A changed height requests another egui layout pass. Intrinsic columns also call `draw` in an
/// invisible sizing UI before drawing. Keep content layout available during `Ui::is_sizing_pass()`
/// and restrict external effects to visible interaction responses.
pub fn grid_row_configured(
    ui: &mut Ui,
    id: Id,
    columns: &[GridColumnConfig<'_>],
    options: GridRowConfig,
    mut draw: impl FnMut(usize, &mut Ui),
) -> Response {
    let id = ui.scope_id().with(id);
    let available = ui.available_width();
    let width = nonnegative(if available.is_infinite() && available.is_sign_positive() {
        ui.clip_rect().width()
    } else {
        available
    });
    let gutter = vec2(nonnegative(options.gutter.x), nonnegative(options.gutter.y));
    let extent = width + gutter.x;
    let unit = extent / 24.0;
    let origin = ui.available_rect_before_wrap().min;
    let viewport = GridBreakpoint::at_width(ui.ctx().content_rect().width());
    let mut order: Vec<_> = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.placement.span > 0)
        .collect();
    order.sort_by_key(|(_, column)| column.placement.order);
    let columns: Vec<_> = order
        .into_iter()
        .map(|(index, column)| {
            let width = column
                .responsive
                .iter()
                .filter(|(breakpoint, _)| *breakpoint <= viewport)
                .max_by_key(|(breakpoint, _)| *breakpoint)
                .map_or(column.width, |(_, width)| *width);
            let mut intrinsic = |basis, grow, shrink| {
                // The track is capped at the row width. Keep room for the column's gutter
                // even when the contents need to shrink on a non-wrapping row.
                let basis = measure_content(ui, id, index, origin, basis, &mut draw) + gutter.x;
                let basis = if options.wrap || nonnegative(shrink) == 0.0 {
                    basis.min(extent)
                } else {
                    basis
                };
                (basis, grow, shrink, gutter.x)
            };
            let (basis, grow, shrink, min_width) = match width {
                GridColumnWidth::Span => (
                    f32::from(column.placement.span.min(24)) * unit,
                    0.0,
                    0.0,
                    0.0,
                ),
                GridColumnWidth::Fixed(basis) => (basis, 0.0, 0.0, 0.0),
                GridColumnWidth::Fraction(fraction) => (extent * fraction, 0.0, 0.0, 0.0),
                GridColumnWidth::Flex {
                    basis,
                    grow,
                    shrink,
                } => (basis, grow, shrink, 0.0),
                GridColumnWidth::Auto => intrinsic(GridIntrinsicWidth::MaxContent, 1.0, 1.0),
                GridColumnWidth::None => intrinsic(GridIntrinsicWidth::MaxContent, 0.0, 0.0),
                GridColumnWidth::Proportional(factor) => {
                    intrinsic(GridIntrinsicWidth::MaxContent, factor, factor)
                }
                GridColumnWidth::Intrinsic {
                    basis,
                    grow,
                    shrink,
                } => intrinsic(basis, grow, shrink),
            };
            Column {
                index,
                item: FlexItem {
                    size: vec2(nonnegative(basis).max(min_width), 0.0),
                    grow,
                    shrink,
                },
                min_width,
                offset: f32::from(column.placement.offset.min(24)) * unit,
                shift: f32::from(
                    i16::from(column.placement.push.min(24))
                        - i16::from(column.placement.pull.min(24)),
                ) * unit,
            }
        })
        .collect();

    let previous = ui
        .data(|data| data.get_temp::<Vec<f32>>(id))
        .unwrap_or_default();
    let mut measured = Vec::new();
    let min_height = nonnegative(options.min_row_height);
    let mut y = origin.y;
    let mut unseen = columns.as_slice();
    while !unseen.is_empty() {
        let mut used = 0.0;
        let mut count = 0;
        for column in unseen {
            let next = used + column.item.size.x + column.offset;
            if options.wrap && count > 0 && next > extent + f32::EPSILON * extent {
                break;
            }
            used = next;
            count += 1;
        }
        let (line, remaining) = unseen.split_at(count);
        unseen = remaining;
        let items: Vec<_> = line.iter().map(|column| column.item).collect();
        let bases: Vec<_> = items.iter().map(|item| item.size).collect();
        let minimums: Vec<_> = line.iter().map(|column| column.min_width).collect();
        let widths = flex_main_sizes_with_minimums(&items, &bases, 0, extent - used, &minimums);
        let used =
            widths.iter().sum::<f32>() + line.iter().map(|column| column.offset).sum::<f32>();
        let (left, gap) = grid_justification(options.justify, (extent - used).max(0.0), count);
        let row_height = line
            .iter()
            .map(|column| previous.get(column.index).copied().unwrap_or_default())
            .fold(min_height, f32::max);
        let mut actual_height = min_height;
        let mut x = origin.x + left;
        for (column, width) in line.iter().zip(widths) {
            x += column.offset;
            let child_height = previous.get(column.index).copied().unwrap_or_default();
            let free = (row_height - child_height).max(0.0);
            let shift = match options.align {
                GridAlign::Top | GridAlign::Stretch => 0.0,
                GridAlign::Middle => free * 0.5,
                GridAlign::Bottom => free,
            };
            let content_width = (width - gutter.x).max(0.0);
            let height = if options.align == GridAlign::Stretch {
                row_height
            } else {
                child_height
            };
            let rect = Rect::from_min_size(
                pos2(x + column.shift, y + shift),
                vec2(content_width, height),
            );
            let mut child = ui.new_child(
                UiBuilder::new()
                    .scope_id(id.with(column.index))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            // Clipping the x axis keeps overflowing widgets inside their track. Vertical content
            // is measured from min_rect, even when it exceeds the preceding layout pass.
            let mut clip = child.clip_rect();
            clip.min.x = clip.min.x.max(rect.min.x);
            clip.max.x = clip.max.x.min(rect.max.x);
            child.set_clip_rect(clip);
            if content_width > 0.0 {
                draw(column.index, &mut child);
            }
            let height = nonnegative(child.min_rect().height());
            if measured.len() <= column.index {
                measured.resize(column.index + 1, 0.0);
            }
            measured[column.index] = height;
            actual_height = actual_height.max(height);
            x += width + gap;
        }
        y += actual_height.max(row_height) + if unseen.is_empty() { 0.0 } else { gutter.y };
    }
    if measured != previous {
        ui.data_mut(|data| data.insert_temp(id, measured));
        ui.ctx().request_discard("Grid row height changed");
        // Parent resize or the host's pass limit can postpone the measured alignment.
        // Repaint only when egui cannot perform the extra layout pass immediately.
        if !ui.ctx().will_discard() {
            ui.ctx().request_repaint();
        }
    }
    let rect = Rect::from_min_max(origin, pos2(origin.x + width, y));
    ui.advance_cursor_after_rect(rect);
    ui.interact(rect, id, Sense::hover())
}

/// Measure a column without registering visible input. Example: MaxContent lays out a long label without wrapping.
fn measure_content(
    ui: &mut Ui,
    id: Id,
    index: usize,
    origin: egui::Pos2,
    basis: GridIntrinsicWidth,
    draw: &mut impl FnMut(usize, &mut Ui),
) -> f32 {
    let width = match basis {
        GridIntrinsicWidth::MaxContent => f32::INFINITY,
        GridIntrinsicWidth::MinContent => 0.0,
    };
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt((id, "intrinsic", index, basis as u8))
            .max_rect(Rect::from_min_size(origin, vec2(width, f32::INFINITY)))
            .layout(Layout::top_down(Align::Min))
            .ui_stack_info(UiStackInfo::default().with_tag_value("egui-antd-grid-intrinsic", basis))
            .invisible()
            .sizing_pass(),
    );
    draw(index, &mut child);
    nonnegative(child.min_rect().width())
}

/// Measure the widest unbreakable text segment during Grid sizing. Example: `a wider word` measures `wider`.
pub(crate) fn grid_min_content_width(
    ui: &Ui,
    text: &str,
    format: &egui::TextFormat,
) -> Option<f32> {
    if !ui.is_sizing_pass()
        || ui.stack().iter().find_map(|stack| {
            stack
                .tags()
                .get_downcast::<GridIntrinsicWidth>("egui-antd-grid-intrinsic")
        }) != Some(&GridIntrinsicWidth::MinContent)
    {
        return None;
    }
    let pixel = ui.ctx().pixels_per_point().recip();
    Some(ui.fonts_mut(|fonts| {
        let mut start = 0;
        let mut widest = 0.0_f32;
        for (end, _) in unicode_linebreak::linebreaks(text) {
            let segment = text[start..end].trim_end_matches([' ', '\t', '\n', '\r']);
            let job = egui::text::LayoutJob::simple_format(segment.to_owned(), format.clone());
            let galley = fonts.layout_job(job);
            widest = widest.max(galley.size().x.max(galley.intrinsic_size().x));
            start = end;
        }
        // Epaint snaps positions relative to each paragraph, then reuses them when wrapping.
        // One device pixel covers the two edges when the same word starts later in a paragraph.
        if widest > 0.0 { widest + pixel } else { 0.0 }
    }))
}
