use std::cmp::Ordering;

use super::OptionItem;

/// A Select entry passed to the search sorter.
#[derive(Clone, Copy, Debug)]
pub enum SelectSortItem<'a> {
    /// A concrete option from the caller.
    Option(OptionItem<'a>),
    /// A group heading.
    Group(&'a str),
}

impl SelectSortItem<'_> {
    /// Return the text used for an alphabetical comparison. Example: an option can compare beside a heading.
    pub fn label(&self) -> &str {
        match self {
            Self::Option(option) => option.label,
            Self::Group(label) => label,
        }
    }
}

/// A heading for a consecutive range of options in a Select list.
///
/// Supply nonempty groups ordered by first option and without overlap. Options outside
/// the ranges remain ungrouped and keep their original selection indices.
#[derive(Clone, Copy, Debug)]
pub struct SelectGroup<'a> {
    /// Heading displayed above the first option.
    pub label: &'a str,
    /// First option index in this group, inclusive.
    pub start: usize,
    /// Last option index boundary, exclusive.
    pub end: usize,
}

/// A row in the Select popup before viewport clipping.
#[derive(Clone, Copy)]
pub(super) enum SelectRow<'a> {
    /// A noninteractive heading.
    Group(&'a str),
    /// A tag proposed from the current query.
    CreateTag(&'a str),
    /// A selectable option identified by the caller's index.
    Option {
        /// Index in the original option slice.
        index: usize,
        /// Whether to indent the option under its group heading.
        grouped: bool,
    },
}

/// Map popup rows to source indices. Searching materializes matches; the unfiltered list
/// borrows the group boundaries and calculates row positions as needed.
pub(super) struct SelectRows<'a> {
    /// Group headings in source option order.
    groups: &'a [SelectGroup<'a>],
    /// Count of visible source options before filtering.
    count: usize,
    /// Filtered rows, when a search is active.
    filtered: Option<Vec<SelectRow<'a>>>,
    /// Proposed tag before the ordinary options.
    create_tag: Option<&'a str>,
}

impl<'a> SelectRows<'a> {
    /// Build the row mapping. Example: heading + two items yields three rows.
    pub(super) fn new(groups: &'a [SelectGroup<'a>], count: usize) -> Self {
        let groups = &groups[..groups.partition_point(|group| group.start < count)];
        Self {
            groups,
            count,
            filtered: None,
            create_tag: None,
        }
    }

    /// Prepend a proposed tag. Example: an unmatched query becomes the first selectable row.
    pub(super) fn prepend_tag(&mut self, tag: &'a str) {
        self.create_tag = Some(tag);
    }

    /// Retain matching options and their headings. Example: searching a title reveals its entire group.
    pub(super) fn filter(
        &mut self,
        matches_option: impl Fn(usize) -> bool,
        matches_group: impl Fn(&str) -> bool,
        keeps_index: impl Fn(usize) -> bool,
    ) {
        let mut rows = Vec::new();
        let mut next_option = 0;
        let matches = |index| keeps_index(index) && matches_option(index);
        for group in self.groups {
            let start = group.start.max(next_option).min(self.count);
            let end = group.end.max(start).min(self.count);
            push_matching_options(&mut rows, next_option..start, false, &matches);
            let heading = rows.len();
            rows.push(SelectRow::Group(group.label));
            let group_matches = matches_group(group.label);
            push_matching_options(&mut rows, start..end, true, &|index| {
                keeps_index(index) && (group_matches || matches_option(index))
            });
            if rows.len() == heading + 1 {
                rows.pop();
            }
            next_option = end;
        }
        push_matching_options(&mut rows, next_option..self.count, false, &matches);
        self.filtered = Some(rows);
    }

    /// Sort siblings and group children independently. Example: reordering a heading carries its children.
    pub(super) fn sort(
        &mut self,
        choices: &[OptionItem<'a>],
        compare: impl Fn(SelectSortItem<'a>, SelectSortItem<'a>) -> Ordering,
    ) {
        let mut rows = if let Some(mut rows) = self.filtered.take() {
            if let Some(tag) = self.create_tag {
                rows.insert(0, SelectRow::CreateTag(tag));
            }
            rows
        } else {
            (0..self.len())
                .filter_map(|index| self.row(index))
                .collect()
        };
        self.create_tag = None;
        let sort_item = |row| match row {
            SelectRow::Group(label) => SelectSortItem::Group(label),
            SelectRow::CreateTag(label) => SelectSortItem::Option(OptionItem {
                label,
                enabled: true,
            }),
            SelectRow::Option { index, .. } => SelectSortItem::Option(choices[index]),
        };
        if self.groups.is_empty() {
            rows.sort_by(|a, b| compare(sort_item(*a), sort_item(*b)));
            self.filtered = Some(rows);
            return;
        }
        let mut siblings = Vec::new();
        let mut start = 0;
        while start < rows.len() {
            let mut end = start + 1;
            if matches!(rows[start], SelectRow::Group(_)) {
                while matches!(rows.get(end), Some(SelectRow::Option { grouped: true, .. })) {
                    end += 1;
                }
                rows[start + 1..end].sort_by(|a, b| compare(sort_item(*a), sort_item(*b)));
            }
            siblings.push(start..end);
            start = end;
        }
        siblings.sort_by(|a, b| compare(sort_item(rows[a.start]), sort_item(rows[b.start])));
        self.filtered = Some(
            siblings
                .into_iter()
                .flat_map(|range| rows[range].iter().copied())
                .collect(),
        );
    }

    /// Return the row count for the virtual viewport. Example: one group adds one row.
    pub(super) fn len(&self) -> usize {
        self.filtered
            .as_ref()
            .map_or(self.count + self.groups.len(), Vec::len)
            + usize::from(self.create_tag.is_some())
    }

    /// Map a displayed row back to its title or source option.
    pub(super) fn row(&self, row: usize) -> Option<SelectRow<'a>> {
        if row >= self.len() {
            return None;
        }
        let row = if let Some(tag) = self.create_tag {
            if row == 0 {
                return Some(SelectRow::CreateTag(tag));
            }
            row - 1
        } else {
            row
        };
        if let Some(filtered) = &self.filtered {
            return filtered.get(row).copied();
        }
        let mut lower = 0;
        let mut upper = self.groups.len();
        while lower < upper {
            let middle = lower + (upper - lower) / 2;
            if self.groups[middle].start + middle < row {
                lower = middle + 1;
            } else {
                upper = middle;
            }
        }
        let previous = lower;
        if let Some(group) = self.groups.get(previous)
            && group.start.saturating_add(previous) == row
        {
            return Some(SelectRow::Group(group.label));
        }
        let index = row.saturating_sub(previous);
        let grouped = previous
            .checked_sub(1)
            .and_then(|position| self.groups.get(position))
            .is_some_and(|group| (group.start..group.end).contains(&index));
        (index < self.count).then_some(SelectRow::Option { index, grouped })
    }

    /// Find a selected option's popup row independently of the inserted headings.
    pub(super) fn position(&self, index: usize) -> Option<usize> {
        let position = if let Some(filtered) = &self.filtered {
            filtered.iter().position(
                |row| matches!(row, SelectRow::Option { index: source, .. } if *source == index),
            )
        } else {
            (index < self.count)
                .then(|| index + self.groups.partition_point(|group| group.start <= index))
        };
        position.map(|index| index + usize::from(self.create_tag.is_some()))
    }
}

/// Append visible source options and retain their original index and indentation.
/// Example: skipping one disabled match does not renumber subsequent data.
fn push_matching_options<'a>(
    rows: &mut Vec<SelectRow<'a>>,
    range: std::ops::Range<usize>,
    grouped: bool,
    matches: &impl Fn(usize) -> bool,
) {
    rows.extend(
        range
            .filter(|&index| matches(index))
            .map(|index| SelectRow::Option { index, grouped }),
    );
}
