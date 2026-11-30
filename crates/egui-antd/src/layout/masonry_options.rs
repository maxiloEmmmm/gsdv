use egui::{Align, Id, Layout, Rect, Ui, UiBuilder, vec2};
use std::collections::HashMap;

use super::{
    GridBreakpoint, MasonryItem, masonry_column_width, masonry_geometry, masonry_with, nonnegative,
};

/// One Masonry property that may vary by viewport breakpoint.
#[derive(Clone, Copy, Debug)]
pub enum MasonryResponsive<'a, T> {
    /// Use the same property at every viewport size.
    Fixed(T),
    /// Use the highest defined breakpoint at or below the current viewport.
    Breakpoints(&'a [(GridBreakpoint, T)]),
}

/// Column and gutter configuration for a responsive Masonry.
#[derive(Clone, Copy, Debug)]
pub struct MasonryOptions<'a> {
    /// Fixed or viewport-dependent number of columns.
    pub columns: MasonryResponsive<'a, usize>,
    /// Gap between columns.
    pub horizontal_gap: MasonryResponsive<'a, f32>,
    /// Gap between items in a column. Omission copies the resolved horizontal gap.
    pub vertical_gap: Option<MasonryResponsive<'a, f32>>,
}

impl Default for MasonryOptions<'_> {
    /// Use three columns with no gutters.
    fn default() -> Self {
        Self {
            columns: MasonryResponsive::Fixed(3),
            horizontal_gap: MasonryResponsive::Fixed(0.0),
            vertical_gap: None,
        }
    }
}

/// Lay out cards using viewport breakpoints. Example: configure one column at XS and three at MD.
pub fn masonry_responsive(
    ui: &mut Ui,
    options: MasonryOptions<'_>,
    items: &[MasonryItem],
    draw: impl FnMut(&mut Ui, usize),
) -> Vec<usize> {
    let (columns, gap) = resolve(ui, options);
    masonry_with(ui, columns, gap, items, draw)
}

/// A Masonry card with stable identity and an optional explicit height.
#[derive(Clone, Copy, Debug)]
pub struct MasonryMeasuredItem {
    /// A unique ID that stays with this card through changes to the input order.
    pub key: Id,
    /// Fixed height in points. Omission measures the drawn content.
    pub height: Option<f32>,
    /// Preferred column, clamped to the last available column.
    pub column: Option<usize>,
}

/// Heights from the previous layout at the same column width.
#[derive(Clone, Default)]
struct MeasuredHeights {
    /// Width used for the last measurement.
    width: f32,
    /// Stored height for each card with automatic sizing.
    heights: HashMap<Id, f32>,
}

/// Draw cards and measure automatic heights. Example: enabling fresh reflows after an item expands.
/// Render each item once per pass. A newly measured height takes effect on the next egui pass.
pub fn masonry_measured(
    ui: &mut Ui,
    id: Id,
    options: MasonryOptions<'_>,
    items: &[MasonryMeasuredItem],
    fresh: bool,
    mut draw: impl FnMut(&mut Ui, usize),
) -> Vec<usize> {
    let (columns, gap) = resolve(ui, options);
    let available = nonnegative(ui.available_width());
    let width = masonry_column_width(available, columns, gap.x);
    let cache_id = ui.make_persistent_id((id, "masonry heights"));
    let mut cache = ui
        .data_mut(|data| data.remove_temp::<MeasuredHeights>(cache_id))
        .unwrap_or_default();
    if (cache.width - width).abs() > 0.01 {
        cache.width = width;
        cache.heights.clear();
    }
    let known = items
        .iter()
        .map(|item| MasonryItem {
            column: item.column,
            height: item
                .height
                .or_else(|| cache.heights.get(&item.key).copied())
                .unwrap_or(0.0),
        })
        .collect::<Vec<_>>();
    let geometry = masonry_geometry(available, columns, gap, &known);
    let (_, container) = ui.allocate_space(geometry.size);
    let live: std::collections::HashSet<_> = items
        .iter()
        .filter(|item| item.height.is_none())
        .map(|item| item.key)
        .collect();
    cache.heights.retain(|key, _| live.contains(key));
    let mut changed = false;
    for (index, &(_, relative)) in geometry.cells.iter().enumerate() {
        let item = items[index];
        let rect = relative.translate(container.min.to_vec2());
        let rect_for_child = if item.height.is_some() {
            rect
        } else {
            // Height-aware content can use its natural extent while this pass measures it.
            Rect::from_min_size(rect.min, vec2(rect.width(), f32::INFINITY))
        };
        let measured = cache.heights.get(&item.key).copied();
        let initial = item.height.is_none() && measured.is_none();
        let mut builder = UiBuilder::new()
            .id_salt((id, item.key))
            .max_rect(rect_for_child)
            .layout(Layout::top_down(Align::Min));
        if initial {
            // Avoid drawing overlapping cards at provisional positions on the first pass.
            builder = builder.invisible().sizing_pass();
        }
        let mut child = ui.new_child(builder);
        child.set_clip_rect(child.clip_rect().intersect(rect));
        draw(&mut child, index);
        if item.height.is_none() {
            let height = if fresh || initial {
                nonnegative(child.min_rect().height())
            } else {
                measured.unwrap_or_default()
            };
            changed |= measured.is_none_or(|previous| (previous - height).abs() > 0.01);
            cache.heights.insert(item.key, height);
        }
    }
    ui.data_mut(|data| data.insert_temp(cache_id, cache));
    if changed {
        ui.ctx().request_repaint();
    }
    geometry
        .cells
        .into_iter()
        .map(|(column, _)| column)
        .collect()
}

/// Resolve columns and both gutters against the actual viewport. Example: MD takes priority over SM.
fn resolve(ui: &Ui, options: MasonryOptions<'_>) -> (usize, egui::Vec2) {
    let breakpoint = GridBreakpoint::at_width(ui.ctx().content_rect().width());
    let columns = responsive(options.columns, breakpoint).unwrap_or(1).max(1);
    let horizontal = responsive(options.horizontal_gap, breakpoint).unwrap_or(0.0);
    let vertical = options
        .vertical_gap
        .and_then(|value| responsive(value, breakpoint))
        .unwrap_or(horizontal);
    (
        columns,
        vec2(nonnegative(horizontal), nonnegative(vertical)),
    )
}

/// Select the latest matching configured breakpoint. Example: MD inherits SM when MD is absent.
fn responsive<T: Copy>(value: MasonryResponsive<'_, T>, breakpoint: GridBreakpoint) -> Option<T> {
    match value {
        MasonryResponsive::Fixed(value) => Some(value),
        MasonryResponsive::Breakpoints(values) => values
            .iter()
            .filter(|(point, _)| *point as u8 <= breakpoint as u8)
            .max_by_key(|(point, _)| *point as u8)
            .map(|(_, value)| *value),
    }
}
