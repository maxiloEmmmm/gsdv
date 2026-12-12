//! Pascal arrays with their declared index ranges.
//!
//! The WEB programs declare arrays like `array[1..buf_size] of char` or
//! `array[0..256] of …`; `PArray` keeps those bounds so the port indexes with
//! the WEB subscripts (`self.buffer[self.loc]`) instead of shifted `usize`s.

use std::ops::{Index, IndexMut};

/// A Pascal `array[lo..hi] of T`, indexed with `i32`.
/// Example: `PArray::new(-2, 2, 0)[-2] -> 0`.
#[derive(Clone, Debug)]
pub struct PArray<T> {
    /// Lowest legal index (`lo`).
    pub lo: i32,
    /// Storage for `lo..=hi`.
    pub v: Vec<T>,
}

impl<T: Clone> PArray<T> {
    /// Allocates `array[lo..hi]` filled with `init`.
    /// Example: `PArray::new(1, 3, 0u8).v.len() -> 3`.
    pub fn new(lo: i32, hi: i32, init: T) -> Self {
        PArray {
            lo,
            v: vec![init; (hi - lo + 1).max(0) as usize],
        }
    }
}

impl<T> Index<i32> for PArray<T> {
    type Output = T;
    #[inline]
    fn index(&self, i: i32) -> &T {
        &self.v[(i - self.lo) as usize]
    }
}

impl<T> IndexMut<i32> for PArray<T> {
    #[inline]
    fn index_mut(&mut self, i: i32) -> &mut T {
        &mut self.v[(i - self.lo) as usize]
    }
}
