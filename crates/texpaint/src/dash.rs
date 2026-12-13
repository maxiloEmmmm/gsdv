//! Dash patterns (PDF `d`, ISO 32000-1 §8.4.3.6) cutting a subpath into
//! dashes by arc length.
//!
//! - The array alternates on and off lengths starting with on; an odd
//!   count repeats (`[3]` = 3 on 3 off; `[2 1 3]` = on 2, off 1, on 3,
//!   off 2, on 1, off 3).
//! - The phase is the distance into the pattern where each subpath
//!   starts; the pattern restarts at every subpath.
//! - A zero on-length is a dash of length 0: it draws its caps only (a
//!   dot for round caps, a square along the path for square caps). A
//!   dash that would start exactly at the subpath's end draws nothing,
//!   zero-length ones included (as CoreGraphics draws them).
//! - A closed subpath is dashed along its closing segment too; a dash
//!   that runs through its start is not joined there (as CoreGraphics
//!   draws it): it ends and restarts with caps.
//! - An empty array, a negative or non-finite length, or all lengths
//!   zero is a solid line (the spec forbids them; readers draw solid).
//!
//! Curves are cut at exact arc lengths: per cubic, a table of 5-point
//! Gauss–Legendre lengths over pieces flat to the tolerance, then
//! Newton's method inside a piece; the cut is the exact sub-cubic.

use crate::segment::{Seg, V2};

/// A dash pattern as PDF's `d` operator gives it, in user-space units.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Dash {
    /// On and off lengths, alternating, starting with on.
    pub array: Vec<f32>,
    /// Distance into the pattern at which every subpath starts.
    pub phase: f32,
}

/// Most dashes one subpath may produce; past it the subpath is stroked
/// solid (a tiny pattern on a long path would otherwise allocate without
/// bound while drawing, at that density, nearly the solid line anyway).
pub const MAX_DASHES: f64 = 100_000.0;

/// A validated pattern: the entry and remaining length where every
/// subpath starts.
#[derive(Clone, Debug)]
pub(crate) struct Pattern<'a> {
    /// The lengths as given.
    array: &'a [f32],
    /// Entries per period: the array's length, doubled when odd.
    entries: usize,
    /// Total length of one period.
    period: f64,
    /// Entry index at the start of a subpath (even = on).
    first: usize,
    /// What remains of that entry there.
    first_left: f64,
}

/// One piece of a dashed subpath, handed to the stroker.
#[derive(Debug)]
pub(crate) enum Piece<'a> {
    /// A dash with length: its segments (open, capped at both ends).
    Run(&'a [Seg]),
    /// A zero-length dash at a point with the path's direction there.
    Dot(V2, V2),
}

impl<'a> Pattern<'a> {
    /// The pattern of `dash`, `None` when it draws a solid line (module
    /// docs). Example: `[3 1] 4` -> starts at entry 0 with 3 left;
    /// `[] 0` -> `None`.
    pub fn new(dash: &'a Dash) -> Option<Pattern<'a>> {
        let a = &dash.array;
        if a.is_empty() || !a.iter().all(|&v| v.is_finite() && v >= 0.0) {
            return None;
        }
        let entries = if a.len() % 2 == 1 {
            2 * a.len()
        } else {
            a.len()
        };
        let len = |i: usize| a[i % a.len()] as f64;
        let period: f64 = (0..entries).map(len).sum();
        if period <= 0.0 || !period.is_finite() || !dash.phase.is_finite() {
            return None;
        }
        // Skip whole entries the phase passes; a phase landing exactly
        // on an entry's end starts the next one (no zero-length dash
        // there), but a zero entry at phase 0 is kept (a dot).
        let mut p = (dash.phase as f64).rem_euclid(period);
        let mut i = 0;
        while p >= len(i) && (p > 0.0 || len(i) > 0.0) {
            p -= len(i);
            i = (i + 1) % entries;
        }
        Some(Pattern {
            array: a,
            entries,
            period,
            first: i,
            first_left: len(i) - p,
        })
    }

    /// True when a subpath starts inside an on entry, which decides
    /// whether a degenerate subpath (one point) draws its dot.
    /// Example: `[3 1] 0` -> `true`; `[3 1] 3` -> `false`.
    pub fn starts_on(&self) -> bool {
        self.first.is_multiple_of(2)
    }

    /// Length of entry `i`. Example: `[2 1 3]`, entry 4 -> `1`.
    fn len(&self, i: usize) -> f64 {
        self.array[i % self.array.len()] as f64
    }
}

/// Reusable buffers for [`split`].
#[derive(Default, Debug)]
pub(crate) struct Scratch {
    /// Every segment's length table, one after another.
    tables: Vec<f64>,
    /// Where each segment's table starts in `tables`.
    starts: Vec<usize>,
    /// The dash being collected.
    run: Vec<Seg>,
}

/// Cuts one subpath's segments (zero-length ones already removed; a
/// closed subpath's closing segment included) into dashes, calling `emit`
/// for each in order. `tol` bounds the curves' flatness for arc-length
/// quadrature. Returns `false`, emitting nothing, when the subpath would
/// produce more than [`MAX_DASHES`] dashes.
/// Example: line `(0,0)-(10,0)`, `[3 2]` phase 0 -> `Run` 0–3, 5–8.
pub(crate) fn split(
    segs: &[Seg],
    pat: &Pattern,
    tol: f64,
    scratch: &mut Scratch,
    mut emit: impl FnMut(Piece),
) -> bool {
    let Scratch {
        tables,
        starts,
        run,
    } = scratch;
    tables.clear();
    starts.clear();
    run.clear();
    let mut total = 0.0;
    for s in segs {
        starts.push(tables.len());
        s.length_table(tol, tables);
        total += tables[tables.len() - 1];
    }
    if total / pat.period * pat.entries as f64 > MAX_DASHES {
        return false;
    }
    starts.push(tables.len());

    let mut i = pat.first;
    let mut left = pat.first_left;
    for (k, seg) in segs.iter().enumerate() {
        let table = &tables[starts[k]..starts[k + 1]];
        let len = table[table.len() - 1];
        let mut pos = 0.0;
        let mut t = 0.0;
        loop {
            if left <= 0.0 {
                // The entry ends here: an on entry closes its dash.
                if i.is_multiple_of(2) {
                    let at_end = k + 1 == segs.len() && pos >= len;
                    if run.is_empty() {
                        if at_end {
                            // A dash starting at the subpath's very end
                            // draws nothing, zero-length ones included.
                            break;
                        }
                        let dir = seg.dir_at(t).unwrap_or(V2::new(1.0, 0.0));
                        emit(Piece::Dot(seg.point(t), dir));
                    } else {
                        emit(Piece::Run(&run[..]));
                        run.clear();
                    }
                }
                i = (i + 1) % pat.entries;
                left = pat.len(i);
                continue;
            }
            if pos >= len {
                break;
            }
            let (next_pos, next_t) = if left >= len - pos {
                left -= len - pos;
                (len, 1.0)
            } else {
                let p = pos + left;
                left = 0.0;
                (p, seg.param_at(table, p))
            };
            if i.is_multiple_of(2) && next_t > t {
                // A piece below f64 resolution is no segment; a dash
                // made only of such pieces ends as a dot.
                let piece = seg.sub(t, next_t);
                if !piece.is_point() {
                    run.push(piece);
                }
            }
            pos = next_pos;
            t = next_t;
        }
    }
    if i.is_multiple_of(2) && !run.is_empty() {
        emit(Piece::Run(&run[..]));
        run.clear();
    }
    true
}

#[cfg(test)]
#[path = "dash_test.rs"]
mod tests;
