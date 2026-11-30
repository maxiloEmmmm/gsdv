use egui::{Align, Galley, Rect, Response, Sense, Ui, Vec2, vec2};

use super::{FlexOptions, GridJustify, grid_justification, nonnegative, split_panel};

/// Dimensions and main-axis flex factors for a child.
#[derive(Clone, Copy, Debug)]
pub struct FlexItem {
    /// Basis before flexing and intrinsic cross-axis extent.
    pub size: Vec2,
    /// Relative share of positive free space.
    pub grow: f32,
    /// Basis-weighted share of negative free space.
    pub shrink: f32,
}

impl FlexItem {
    /// Create an inflexible child. Example: a 40-point icon keeps its width.
    pub fn fixed(size: Vec2) -> Self {
        Self {
            size,
            grow: 0.0,
            shrink: 0.0,
        }
    }
}

/// Layout options for Flex when child sizes are available before drawing.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlexItemsOptions {
    /// Main axis, cross alignment, stretching, reversal and gaps.
    pub flex: FlexOptions,
    /// Optional container height. Vertical wrapping uses this or the current available height.
    pub height: Option<f32>,
    /// How to position children along each line after flex factors are applied.
    pub justify: GridJustify,
    /// Lay out successive lines from the far cross edge when wrapping.
    pub wrap_reverse: bool,
}

/// Lay out measured children once. Example: a pair of growing items share the remaining row width.
pub fn flex_items(
    ui: &mut Ui,
    options: FlexItemsOptions,
    items: &[FlexItem],
    draw: impl FnMut(&mut Ui, usize),
) -> Response {
    layout_items(ui, options, items, None, draw)
}

/// Get the first row's baseline relative to the galley origin. Example: add a label's top inset to this value.
pub fn text_baseline(galley: &Galley) -> Option<f32> {
    let row = galley.rows.first()?;
    row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y)
}

/// Align measured children by their first text baseline, independently on each wrapped row.
/// Example: pair baselines `[Some(12.0), Some(24.0)]` to move the first child down by 12 points.
/// A missing baseline uses the item's bottom edge. Vertical layouts use `options.flex.align`.
pub fn flex_items_with_baselines(
    ui: &mut Ui,
    options: FlexItemsOptions,
    items: &[FlexItem],
    baselines: &[Option<f32>],
    draw: impl FnMut(&mut Ui, usize),
) -> Response {
    layout_items(ui, options, items, Some(baselines), draw)
}

/// Lay out measured Space children and align each row's text, including measured separators.
/// Example: insert a separator as its own item and give it the baseline of its content.
pub fn space_with_baselines(
    ui: &mut Ui,
    mut options: super::FlexOptions,
    items: &[FlexItem],
    baselines: &[Option<f32>],
    draw: impl FnMut(&mut Ui, usize),
) -> Response {
    options.wrap &= !options.vertical;
    flex_items_with_baselines(
        ui,
        FlexItemsOptions {
            flex: options,
            ..Default::default()
        },
        items,
        baselines,
        draw,
    )
}

/// Distribute measured items along both axes. Example: baseline alignment combines each line's highest ascent and descent.
fn layout_items(
    ui: &mut Ui,
    options: FlexItemsOptions,
    items: &[FlexItem],
    baselines: Option<&[Option<f32>]>,
    mut draw: impl FnMut(&mut Ui, usize),
) -> Response {
    let main = usize::from(options.flex.vertical);
    let cross = 1 - main;
    let gap = vec2(
        nonnegative(options.flex.gap.x),
        nonnegative(options.flex.gap.y),
    );
    let sizes: Vec<_> = items
        .iter()
        .map(|item| vec2(nonnegative(item.size.x), nonnegative(item.size.y)))
        .collect();
    let baselines = baselines.filter(|_| main == 0);
    let item_baseline = |index: usize| {
        baselines
            .and_then(|values| values.get(index).copied().flatten())
            .filter(|value| value.is_finite())
            .unwrap_or(sizes[index].y)
            .clamp(0.0, sizes[index].y)
    };
    let natural_main = sizes.iter().map(|size| size[main]).sum::<f32>()
        + gap[main] * items.len().saturating_sub(1) as f32;
    let width = nonnegative(ui.available_width());
    let height = options.height.map(nonnegative);
    let main_extent = if main == 0 {
        width
    } else if options.flex.wrap {
        height.unwrap_or_else(|| ui.available_height().min(natural_main).max(0.0))
    } else {
        height.unwrap_or(natural_main)
    };
    let mut lines = Vec::new();
    let mut start = 0;
    let mut used = 0.0;
    let mut line_cross: f32 = 0.0;
    let mut line_baseline: f32 = 0.0;
    let mut below_baseline: f32 = 0.0;
    for (index, size) in sizes.iter().enumerate() {
        let trailing = if index == start { 0.0 } else { gap[main] };
        if options.flex.wrap && index > start && used + trailing + size[main] > main_extent {
            lines.push((start..index, used, line_cross, line_baseline));
            start = index;
            used = 0.0;
            line_cross = 0.0;
            line_baseline = 0.0;
            below_baseline = 0.0;
        } else {
            used += trailing;
        }
        used += size[main];
        if baselines.is_some() {
            let baseline = item_baseline(index);
            line_baseline = line_baseline.max(baseline);
            below_baseline = below_baseline.max(size[cross] - baseline);
            line_cross = line_baseline + below_baseline;
        } else {
            line_cross = line_cross.max(size[cross]);
        }
    }
    if !items.is_empty() {
        lines.push((start..items.len(), used, line_cross, line_baseline));
    }
    let natural_cross = lines.iter().map(|(_, _, cross, _)| cross).sum::<f32>()
        + gap[cross] * lines.len().saturating_sub(1) as f32;
    let cross_extent = if cross == 0 {
        width
    } else {
        height.unwrap_or(natural_cross)
    };
    let desired = if main == 0 {
        vec2(main_extent, cross_extent)
    } else {
        vec2(cross_extent, main_extent)
    };
    let (id, container) = ui.allocate_space(desired);
    let reverse_lines = options.flex.wrap && options.wrap_reverse;
    let mut cross_offset = 0.0;
    for (range, used, mut line_cross, line_baseline) in lines {
        if !options.flex.wrap && cross_extent > line_cross {
            line_cross = cross_extent;
        }
        let free = main_extent - used;
        let flexing = flex_main_sizes(&items[range.clone()], &sizes[range.clone()], main, free);
        let final_used =
            flexing.iter().sum::<f32>() + gap[main] * range.len().saturating_sub(1) as f32;
        let (mut main_offset, extra_gap) = grid_justification(
            options.justify,
            (main_extent - final_used).max(0.0),
            range.len(),
        );
        let cross_start = if reverse_lines {
            cross_extent - cross_offset - line_cross
        } else {
            cross_offset
        };
        for (index, main_size) in range.zip(flexing) {
            let mut size = sizes[index];
            size[main] = main_size;
            if options.flex.stretch && baselines.is_none() {
                size[cross] = line_cross;
            }
            let mut min = container.min;
            min[main] += if options.flex.reverse {
                main_extent - main_offset - main_size
            } else {
                main_offset
            };
            let remainder = line_cross - size[cross];
            min[cross] += cross_start
                + if baselines.is_some() {
                    line_baseline - item_baseline(index)
                } else {
                    match options.flex.align {
                        Align::Min => 0.0,
                        Align::Center => remainder * 0.5,
                        Align::Max => remainder,
                    }
                };
            split_panel(ui, id.with(index), Rect::from_min_size(min, size), |ui| {
                draw(ui, index)
            });
            main_offset += main_size + gap[main] + extra_gap;
        }
        cross_offset += line_cross + gap[cross];
    }
    ui.interact(container, id, Sense::hover())
}

/// Distribute free space using grow or scaled shrink factors. Example: zero shrink preserves the basis.
pub(super) fn flex_main_sizes(
    items: &[FlexItem],
    sizes: &[Vec2],
    main: usize,
    free: f32,
) -> Vec<f32> {
    flex_main_sizes_with_minimums(items, sizes, main, free, &[])
}

/// Distribute free space down to optional item floors. Example: a 60-point floor stops shrinking at 60.
pub(super) fn flex_main_sizes_with_minimums(
    items: &[FlexItem],
    sizes: &[Vec2],
    main: usize,
    free: f32,
    minimums: &[f32],
) -> Vec<f32> {
    let mut result: Vec<_> = sizes.iter().map(|size| size[main]).collect();
    if free >= 0.0 {
        let total = items
            .iter()
            .map(|item| nonnegative(item.grow))
            .sum::<f32>()
            .max(1.0);
        for (extent, item) in result.iter_mut().zip(items) {
            *extent += free * (nonnegative(item.grow) / total);
        }
        return result;
    }
    let mut remaining = -free;
    let mut active: Vec<_> = result
        .iter()
        .zip(items)
        .map(|(&basis, item)| basis * nonnegative(item.shrink))
        .collect();
    let weight: f32 = items
        .iter()
        .zip(&active)
        .filter(|(_, factor)| **factor > 0.0)
        .map(|(item, _)| nonnegative(item.shrink))
        .sum();
    remaining *= weight.min(1.0);
    // Freeze children that reach zero and redistribute the remaining deficit.
    loop {
        let total: f32 = active.iter().sum();
        if total <= 0.0 || remaining <= 0.0 {
            break;
        }
        let mut froze = false;
        let requested = remaining;
        for (index, (extent, factor)) in result.iter_mut().zip(&mut active).enumerate() {
            let floor = minimums.get(index).copied().unwrap_or_default();
            let room = *extent - floor;
            if *factor > 0.0 && requested * (*factor / total) >= room {
                remaining -= room;
                *extent = floor;
                *factor = 0.0;
                froze = true;
            }
        }
        if !froze {
            for (index, (extent, factor)) in result.iter_mut().zip(active).enumerate() {
                let floor = minimums.get(index).copied().unwrap_or_default();
                *extent = (*extent - remaining * (factor / total)).max(floor);
            }
            break;
        }
    }
    result
}
