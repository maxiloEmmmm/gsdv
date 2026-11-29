//! Map document-relative selections through external UTF-8 edits.

use std::ops::Range;

use egui::text::CCursorRange;

/// Finds the single replacement between two revisions, e.g. `abc → a中c` yields `1..2, 1`.
pub(super) fn changed_range(old: &str, new: &str) -> (Range<usize>, usize) {
    let prefix = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let old_len = old.chars().count();
    let new_len = new.chars().count();
    let suffix = old
        .chars()
        .rev()
        .zip(new.chars().rev())
        .take(old_len.min(new_len) - prefix)
        .take_while(|(a, b)| a == b)
        .count();
    (prefix..old_len - suffix, new_len - prefix - suffix)
}

/// Maps both directional endpoints, e.g. inserting two characters before `4..6` yields `6..8`.
pub(super) fn map_selection(
    mut selection: CCursorRange,
    old: Range<usize>,
    inserted: usize,
) -> CCursorRange {
    for cursor in [&mut selection.primary, &mut selection.secondary] {
        let index = cursor.index.0;
        // An insertion at the caret follows the inserted text. The start of a replaced
        // selection stays on its left edge, its interior clamps to the replacement end.
        cursor.index.0 = if index < old.start || (index == old.start && !old.is_empty()) {
            index
        } else {
            old.start + inserted + index.saturating_sub(old.end)
        };
    }
    selection.h_pos = None;
    selection
}

/// Finds UTF-8 byte boundaries for a checked character range, e.g. `"a中", 1..2 → 1..4`.
pub(super) fn byte_range(text: &str, chars: Range<usize>) -> Option<Range<usize>> {
    let len = chars.end.checked_sub(chars.start)?;
    let mut offsets = text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(text.len()));
    let start = offsets.nth(chars.start)?;
    let end = if len == 0 {
        start
    } else {
        offsets.nth(len - 1)?
    };
    Some(start..end)
}
