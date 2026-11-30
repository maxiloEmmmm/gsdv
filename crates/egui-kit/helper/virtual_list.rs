//! Variable-height rows with stable keys and a scroll anchor owned by the caller.

use std::{collections::HashMap, fmt::Debug, hash::Hash, ops::Range};

use egui::{Align, Layout, Rect, ScrollArea, Ui, UiBuilder, pos2, scroll_area::ScrollAreaOutput};

/// Geometry for a keyed list. Keep this on the view and replace keys when their order changes.
///
/// Unmounted rows use the supplied estimate. Queries and point updates take O(log n).
/// Replacing keys or invalidating all heights takes O(n).
#[derive(Clone, Debug)]
pub struct VirtualList<K> {
    /// Keys in projected display order.
    keys: Vec<K>,
    /// Fast reverse lookup for navigation, retaining measurements, and restoring anchors.
    indexes: HashMap<K, usize>,
    /// Positive initial height for rows that have never been mounted at the current width.
    estimate: f32,
    /// Measured or estimated height at each zero-based index.
    heights: Vec<f32>,
    /// One-based Fenwick tree containing sums in double precision for distant rows.
    sums: Vec<f64>,
    /// Logical width at the last measurement, in points.
    width: Option<f32>,
    /// First visible row and the distance scrolled into it.
    anchor: Option<(K, f32)>,
    /// External geometry edits that the next scroll area must reconcile with its saved offset.
    geometry_changed: bool,
    /// Offset correction and optional navigation key to apply after egui has committed a frame.
    pending_scroll: Option<(f32, Option<K>)>,
    /// Previous native scroll limit, used to keep programmatic jumps out of rubber-band physics.
    last_max_offset: Option<f32>,
}

impl<K: Eq + Hash + Clone> VirtualList<K> {
    /// Create an empty list, for example `VirtualList::new(24.0)` for compact rows.
    ///
    /// Panics if the estimate is non-finite or below one logical point.
    pub fn new(estimated_height: f32) -> Self {
        assert!(
            estimated_height.is_finite() && estimated_height >= 1.0,
            "expected a finite row height of at least one point"
        );
        Self {
            keys: Vec::new(),
            indexes: HashMap::new(),
            estimate: estimated_height,
            heights: Vec::new(),
            sums: vec![0.0],
            width: None,
            anchor: None,
            geometry_changed: false,
            pending_scroll: None,
            last_max_offset: None,
        }
    }

    /// Replace the projected keys after a data change, for example `replace_keys(0..100_000)`.
    /// Surviving keys retain their heights and the scroll anchor across prepends, deletions, and reorders.
    /// Panics if a key occurs twice, because navigation and widget IDs require unique keys.
    pub fn replace_keys(&mut self, keys: impl IntoIterator<Item = K>) {
        let keys: Vec<_> = keys.into_iter().collect();
        let mut indexes = HashMap::with_capacity(keys.len());
        let mut heights = Vec::with_capacity(keys.len());
        let mut sums = vec![0.0; keys.len() + 1];
        for (i, key) in keys.iter().enumerate() {
            assert!(
                indexes.insert(key.clone(), i).is_none(),
                "duplicate virtual list key"
            );
            let height = self
                .index_of(key)
                .map_or(self.estimate, |i| self.heights[i]);
            heights.push(height);
            // Each Fenwick segment is complete when its right endpoint is reached.
            let end = i + 1;
            sums[end] += f64::from(height);
            let parent = end + low_bit(end);
            if parent < sums.len() {
                sums[parent] += sums[end];
            }
        }
        // If the anchor disappears, keep its old ordinal (or the last remaining row).
        if let Some((key, _)) = &self.anchor
            && !indexes.contains_key(key)
        {
            let index = self
                .index_of(key)
                .unwrap_or(0)
                .min(keys.len().saturating_sub(1));
            self.anchor = keys.get(index).cloned().map(|k| (k, 0.0));
        }
        self.keys = keys;
        self.indexes = indexes;
        self.heights = heights;
        self.sums = sums;
        self.geometry_changed = true;
    }

    /// Number of rows in the current projection, for example `0..len()`.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Check whether the projection has any rows, for example immediately after construction.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Look up a key by display position, for example `key_at(0)` for the first row.
    pub fn key_at(&self, index: usize) -> Option<&K> {
        self.keys.get(index)
    }

    /// Look up the current display position, for example after sorting a table.
    pub fn index_of(&self, key: &K) -> Option<usize> {
        self.indexes.get(key).copied()
    }

    /// Forget heights after changing the font, or after changing individual table column widths.
    pub fn invalidate_measurements(&mut self) {
        self.heights.fill(self.estimate);
        for (end, sum) in self.sums.iter_mut().enumerate().skip(1) {
            *sum = low_bit(end) as f64 * f64::from(self.estimate);
        }
        self.geometry_changed = true;
    }

    /// Invalidate wrapped content on a width change, for example 320 points to 200 points.
    pub fn set_width(&mut self, width: f32) {
        if width.is_finite() && width >= 0.0 && self.width != Some(width) {
            if self.width.is_some() {
                self.invalidate_measurements();
            }
            self.width = Some(width);
        }
    }

    /// Return the top of a row, or the bottom of the list for `row_top(len())`.
    pub fn row_top(&self, index: usize) -> f32 {
        let mut end = index.min(self.len());
        let mut sum = 0.0;
        while end > 0 {
            sum += self.sums[end];
            end -= low_bit(end);
        }
        sum as f32
    }

    /// Return a row's height, for example for allocating a cell. Missing rows have zero height.
    pub fn row_height(&self, index: usize) -> f32 {
        self.heights.get(index).copied().unwrap_or(0.0)
    }

    /// Current total height including estimates, for example to size a scrollbar.
    pub fn total_height(&self) -> f32 {
        self.row_top(self.len())
    }

    /// Record a mounted row's actual height, including its divider or gap. Returns whether it changed.
    /// For example, wrapping a paragraph can change a 24-point estimate to a 56-point measurement.
    pub fn measure(&mut self, index: usize, height: f32) -> bool {
        let Some(current) = self.heights.get_mut(index) else {
            return false;
        };
        if !height.is_finite() || height < 1.0 || *current == height {
            return false;
        }
        let delta = f64::from(height) - f64::from(*current);
        *current = height;
        let mut end = index + 1;
        while end < self.sums.len() {
            self.sums[end] += delta;
            end += low_bit(end);
        }
        self.geometry_changed = true;
        true
    }

    /// Count whole rows ending before a coordinate, including an exact match when requested.
    /// Binary lifting descends one Fenwick branch, for example an offset at row 90,000.
    fn rows_before(&self, offset: f64, inclusive: bool) -> usize {
        let mut index = 0;
        let mut sum = 0.0;
        let mut step = self.len().checked_ilog2().map_or(0, |n| 1usize << n);
        while step > 0 {
            let next = index + step;
            if next <= self.len() {
                let total = sum + self.sums[next];
                // Round at the same boundary as row_top. egui positions use f32, so a
                // fractional height deep in the list may fall between two representable offsets.
                let screen_total = f64::from(total as f32);
                if screen_total < offset || (inclusive && screen_total == offset) {
                    index = next;
                    sum = total;
                }
            }
            step >>= 1;
        }
        index
    }

    /// Return only rows intersecting the viewport, for example offset 24 and height 48 at 24 points per row gives `1..3`.
    pub fn visible_range(&self, offset: f32, viewport_height: f32) -> Range<usize> {
        let top = f64::from(offset);
        let start = self.rows_before(top, true);
        let bottom = top + f64::from(viewport_height);
        if viewport_height <= 0.0 || bottom <= 0.0 || bottom.is_nan() {
            return start..start;
        }
        let end = self
            .rows_before(bottom, false)
            .saturating_add(1)
            .min(self.len());
        start..end
    }

    /// Save the top row before editing geometry, for example before prepending older messages.
    pub fn capture_anchor(&mut self, offset: f32) {
        let index = self
            .rows_before(f64::from(offset), true)
            .min(self.len().saturating_sub(1));
        if let Some(key) = self.keys.get(index) {
            let within = (offset - self.row_top(index)).clamp(0.0, self.row_height(index));
            if let Some((old_key, distance)) = &mut self.anchor
                && *old_key == self.keys[index]
            {
                *distance = within;
            } else {
                self.anchor = Some((key.clone(), within));
            }
        } else {
            self.anchor = None;
        }
    }

    /// Restore the saved key and within-row distance, for example after a resize.
    pub fn anchored_offset(&self) -> Option<f32> {
        let (key, within) = self.anchor.as_ref()?;
        let index = self.index_of(key)?;
        let top = self.row_top(index);
        // Keep part of the row visible if it shrank past its previous within-row offset.
        Some((top + within).min(self.row_top(index + 1).next_down().max(top)))
    }

    /// Return a scroll offset for a known key, for example to navigate to a distant search hit.
    pub fn scroll_to_key(&self, key: &K) -> Option<f32> {
        Some(self.row_top(self.index_of(key)?))
    }

    /// Mount a variable-height list in a dedicated vertical scroll area.
    /// For example, pass `Some(&message_id)` for a one-shot jump and add each message to its row UI.
    /// Rows own their spacing. A row's natural content height is measured after it is drawn.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        mut area: ScrollArea,
        jump: Option<&K>,
        mut draw_row: impl FnMut(&mut Ui, usize, &K),
    ) -> ScrollAreaOutput<Range<usize>>
    where
        K: Debug,
    {
        let pending = self.pending_scroll.take();
        let target = jump
            .and_then(|key| self.scroll_to_key(key))
            .or_else(|| pending.as_ref().map(|(offset, _)| *offset))
            .or_else(|| {
                if self.geometry_changed {
                    self.anchored_offset()
                } else {
                    None
                }
            });
        let jump = jump.cloned().or_else(|| pending.and_then(|(_, key)| key));
        if let Some(offset) = target {
            area = area.vertical_scroll_offset(offset.min(self.last_max_offset.unwrap_or(offset)));
        }
        let mut wanted_offset = None;
        let output = area.content_margin(0).show_viewport(ui, |ui, viewport| {
            if !self.geometry_changed || self.anchor.is_none() {
                self.capture_anchor(viewport.min.y);
            }
            self.set_width(ui.available_width());
            let max_offset = (self.total_height() - viewport.height()).max(0.0);
            // Native wheel overscroll may extend beyond an edge. Correct only after layout edits.
            let offset = if let Some(top) = jump.as_ref().and_then(|key| self.scroll_to_key(key)) {
                top.min(max_offset)
            } else if self.geometry_changed {
                self.anchored_offset().unwrap_or(0.0).clamp(0.0, max_offset)
            } else {
                viewport.min.y
            };
            let start = self.rows_before(f64::from(offset), true);
            let mut index = start;
            let mut top = self.row_top(index);
            let origin = ui.max_rect().min;
            let viewport_top = origin.y + viewport.min.y;
            while index < self.len() && top < offset + viewport.height() {
                let y = viewport_top + (top - offset);
                let bounds = Rect::from_min_max(
                    pos2(origin.x, y),
                    pos2(ui.max_rect().right(), y + self.row_height(index)),
                );
                let key = &self.keys[index];
                // Absolute row IDs keep input focus stable as previous siblings mount or unmount.
                let mut row = ui.new_child(
                    UiBuilder::new()
                        .scope_id(ui.scope_id().with(key))
                        .max_rect(bounds)
                        .layout(Layout::top_down(Align::Min)),
                );
                draw_row(&mut row, index, key);
                self.measure(index, row.min_rect().height().max(1.0));
                index += 1;
                top = self.row_top(index);
            }
            ui.set_min_width(ui.available_width());
            ui.set_min_height(self.total_height());
            let corrected = if let Some(top) = jump.as_ref().and_then(|key| self.scroll_to_key(key))
            {
                top.min((self.total_height() - viewport.height()).max(0.0))
            } else if self.geometry_changed {
                self.anchored_offset()
                    .unwrap_or(0.0)
                    .clamp(0.0, (self.total_height() - viewport.height()).max(0.0))
            } else {
                offset
            };
            if (corrected - viewport.min.y).abs() > 0.5 || (corrected - offset).abs() > 0.5 {
                wanted_offset = Some(corrected);
            }
            self.geometry_changed = false;
            start..index
        });
        self.last_max_offset = Some((output.content_size.y - output.inner_rect.height()).max(0.0));
        if let Some(corrected) = wanted_offset {
            // A resize or bottom-clamped jump can discover taller rows. Set the absolute
            // offset on the next frame: a synthetic scroll delta also feeds kinetic scrolling.
            self.pending_scroll = Some((corrected, jump));
            ui.request_repaint();
        }
        self.capture_anchor(wanted_offset.unwrap_or_else(|| output.state.clamped_offset().y));
        output
    }
}

/// Return the width of a one-based Fenwick segment, for example `low_bit(12) == 4`.
fn low_bit(index: usize) -> usize {
    index & index.wrapping_neg()
}
