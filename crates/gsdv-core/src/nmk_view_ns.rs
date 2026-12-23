//! The NS tabs on top of the left part: their marks and how they fall into lines, for the TUI and
//! the GUI.
use super::NsView;
use std::ops::Range;

impl NsView {
    /// The alarm marks behind its counts: ! 停摆, ~ 疑似空转, R a "which M" question. Example: a
    /// stalled M and one Route question -> "!R"; none -> "".
    pub fn marks(&self) -> String {
        [(self.stall, '!'), (self.spin, '~'), (self.route > 0, 'R')]
            .into_iter()
            .filter_map(|(on, mark)| on.then_some(mark))
            .collect()
    }
}

/// The lines of NS tabs that show: all of them up to two; beyond that the line of the chosen NS
/// and one other, scrolled through the rest. Example: 12 NS in 4 lines, the first chosen, nothing
/// scrolled -> {lines: [0..3, 3..6], before: 0, after: 6}.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NsLines {
    /// The NS of each line shown, top first.
    pub lines: Vec<Range<usize>>,
    /// NS hidden before the scrolled line.
    pub before: usize,
    /// NS hidden behind it.
    pub after: usize,
}

impl NsLines {
    /// Lay out tabs of these `widths` in lines of `width`, `more` of which goes to the hint once
    /// some are hidden. `chosen` always shows; `scroll` counts the other lines and is clamped.
    /// Example: ([5.0; 4], 10.0, 0.0, 3, 0) -> lines [0..2, 2..4], nothing hidden.
    pub fn new(widths: &[f32], width: f32, more: f32, chosen: usize, scroll: &mut usize) -> Self {
        let all = wrap(widths, width);
        if all.len() <= 2 {
            *scroll = 0;
            return Self {
                lines: all,
                ..Self::default()
            };
        }
        let all = wrap(widths, width - more);
        let (own, others): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|line| line.contains(&chosen));
        *scroll = (*scroll).min(others.len() - 1);
        let hidden = |lines: &[Range<usize>]| lines.iter().map(Range::len).sum();
        let (before, after) = (hidden(&others[..*scroll]), hidden(&others[*scroll + 1..]));
        let mut lines = own;
        lines.push(others[*scroll].clone());
        lines.sort_by_key(|line| line.start);
        Self {
            lines,
            before,
            after,
        }
    }
}

/// Fill lines of `width` with tabs in order, at least one in each. Example: ([4.0, 4.0, 9.0],
/// 8.0) -> [0..2, 2..3].
fn wrap(widths: &[f32], width: f32) -> Vec<Range<usize>> {
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut used = 0.0;
    for (at, wide) in widths.iter().enumerate() {
        match lines.last_mut() {
            Some(line) if used + wide <= width => line.end = at + 1,
            _ => {
                lines.push(at..at + 1);
                used = 0.0;
            }
        }
        used += wide;
    }
    lines
}
