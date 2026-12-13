//! Host layer: Pascal arrays on zero-fill pages of their own.
//!
//! `mem`, `font_info`, `str_pool` and `str_start` are sized for the largest
//! job (constants.rs), and a job uses a small part of each. A
//! [`PagedArray`] keeps the index range of a `PArray` but takes its storage
//! straight from the operating system as anonymous zero-fill pages, which
//! become resident only when written, and gives them back when it is
//! dropped. The allocator cannot do that reliably: macOS's `calloc` reuses
//! a freed large block from its cache and then clears it by writing every
//! byte, so a restored engine (old state dropped, new state allocated)
//! would make the whole array resident again.
//!
//! `Globals::clone` (snapshot.rs) copies only the parts TeX uses into such
//! fresh pages ([`PagedArray::clone_live`]).

use std::ops::{Index, IndexMut};
use std::ptr::NonNull;

use crate::packed::MemoryWord;

/// Element types whose zero value (`0`, `MemoryWord(0)`) is all zero
/// bytes, so that zero-fill pages hold an array of zeros.
///
/// # Safety
/// The all-zero byte pattern must be a valid value of the type.
pub unsafe trait ZeroBits: Copy {}

// SAFETY: one `u64`; all zero bytes is `MemoryWord(0)`.
unsafe impl ZeroBits for MemoryWord {}
// SAFETY: all zero bytes is `0`.
unsafe impl ZeroBits for i32 {}
// SAFETY: all zero bytes is `0`.
unsafe impl ZeroBits for u8 {}

/// A Pascal `array[lo..hi] of T` (like `packed::PArray`) on zero-fill
/// pages of its own, indexed by `i32` as in tex.web.
///
/// Example: `PagedArray::<i32>::zeroed(-2, 2)[-2] -> 0`.
pub struct PagedArray<T: ZeroBits> {
    /// Lowest legal index (`lo`).
    pub lo: i32,
    /// First element of the mapping (dangling when `len` is 0).
    ptr: NonNull<T>,
    /// Number of elements, `hi-lo+1`.
    len: usize,
}

// SAFETY: a `PagedArray` owns its pages exclusively, as a `Box<[T]>` owns
// its allocation; sharing `&PagedArray` only reads them.
unsafe impl<T: ZeroBits + Send> Send for PagedArray<T> {}
// SAFETY: as above; `&self` methods never write.
unsafe impl<T: ZeroBits + Sync> Sync for PagedArray<T> {}

impl<T: ZeroBits> PagedArray<T> {
    /// Allocates `array[lo..hi]` of zeros on fresh zero-fill pages; no page
    /// is resident before it is written.
    /// Example: `PagedArray::<MemoryWord>::zeroed(0, 9).len() -> 10`, all `MemoryWord(0)`.
    pub fn zeroed(lo: i32, hi: i32) -> Self {
        let len = (hi - lo + 1).max(0) as usize;
        let ptr = match bytes::<T>(len) {
            0 => NonNull::dangling(),
            n => pages::map(n).cast::<T>(),
        };
        PagedArray { lo, ptr, len }
    }

    /// Number of elements, `hi-lo+1`. Example: `zeroed(1, 3).len() -> 3`.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the array has no element. Example: `zeroed(1, 0).is_empty() -> true`.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// A copy with the same index range in which the elements of `live`
    /// (inclusive ranges `(a, b)`; `a > b` is empty) are copied and every
    /// other element is zero, on fresh pages: only the pages of the copied
    /// ranges become resident. Equal to `self` wherever `self` is zero
    /// outside `live`.
    /// Example: `[1,2,3,4,5]` (lo 0), `live=[(0,1),(4,4)]` -> `[1,2,0,0,5]`.
    pub fn clone_live(&self, live: &[(i32, i32)]) -> Self {
        let mut c = PagedArray::zeroed(self.lo, self.lo + self.len as i32 - 1);
        for &(a, b) in live {
            if a <= b {
                let (i, j) = ((a - self.lo) as usize, (b - self.lo) as usize + 1);
                c.as_mut_slice()[i..j].copy_from_slice(&self.as_slice()[i..j]);
            }
        }
        c
    }

    /// All elements, index `lo` first. Example: `zeroed(5, 6).as_slice() -> [0, 0]`.
    fn as_slice(&self) -> &[T] {
        // SAFETY: `ptr` points to `len` initialized (zero or written)
        // elements owned by `self`, or is dangling with `len` 0.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }

    /// All elements, mutable. Example: `a.as_mut_slice()[0] = 7` sets `a[lo]`.
    fn as_mut_slice(&mut self) -> &mut [T] {
        // SAFETY: as `as_slice`, and `&mut self` is exclusive.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl<T: ZeroBits> Drop for PagedArray<T> {
    /// Gives the pages back to the operating system.
    /// Example: dropping a 40 MB `mem` lowers the resident set by its written pages.
    fn drop(&mut self) {
        let n = bytes::<T>(self.len);
        if n != 0 {
            pages::unmap(self.ptr.cast::<u8>(), n);
        }
    }
}

impl<T: ZeroBits> Index<i32> for PagedArray<T> {
    type Output = T;
    /// `a[i]` for `lo <= i <= hi`. Example: `zeroed(1, 3)[3] -> 0`.
    #[inline]
    fn index(&self, i: i32) -> &T {
        &self.as_slice()[(i - self.lo) as usize]
    }
}

impl<T: ZeroBits> IndexMut<i32> for PagedArray<T> {
    /// `a[i] := x` for `lo <= i <= hi`. Example: `a[2] = 5; a[2] -> 5`.
    #[inline]
    fn index_mut(&mut self, i: i32) -> &mut T {
        let lo = self.lo;
        &mut self.as_mut_slice()[(i - lo) as usize]
    }
}

/// Bytes of `len` elements of `T`; panics on overflow (never with
/// tex.web's capacities). Example: `bytes::<MemoryWord>(3) -> 24`.
fn bytes<T>(len: usize) -> usize {
    len.checked_mul(std::mem::size_of::<T>())
        .expect("array size overflows usize")
}

/// Anonymous zero-fill pages from `mmap` (macOS, 64-bit Linux).
#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
mod pages {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    unsafe extern "C" {
        /// POSIX `mmap` (`off_t` is 64 bits on these targets).
        fn mmap(
            addr: *mut c_void,
            len: usize,
            prot: i32,
            flags: i32,
            fd: i32,
            off: i64,
        ) -> *mut c_void;
        /// POSIX `munmap`.
        fn munmap(addr: *mut c_void, len: usize) -> i32;
    }

    /// `PROT_READ | PROT_WRITE`.
    const PROT_RW: i32 = 0x1 | 0x2;
    /// `MAP_PRIVATE | MAP_ANON` (macOS: `MAP_ANON` is 0x1000).
    #[cfg(target_os = "macos")]
    const MAP_FLAGS: i32 = 0x0002 | 0x1000;
    /// `MAP_PRIVATE | MAP_ANONYMOUS` (Linux: `MAP_ANONYMOUS` is 0x20).
    #[cfg(target_os = "linux")]
    const MAP_FLAGS: i32 = 0x0002 | 0x20;

    /// Maps `n > 0` bytes of private zero-fill memory; panics as an
    /// allocation failure would when the system refuses.
    /// Example: `map(4096)` -> page-aligned pointer to 4096 zero bytes.
    pub(super) fn map(n: usize) -> NonNull<u8> {
        // SAFETY: an anonymous private mapping at an address the system
        // chooses aliases no existing memory.
        let p = unsafe { mmap(std::ptr::null_mut(), n, PROT_RW, MAP_FLAGS, -1, 0) };
        if p as isize == -1 {
            std::alloc::handle_alloc_error(std::alloc::Layout::array::<u8>(n).unwrap());
        }
        NonNull::new(p.cast::<u8>()).expect("mmap returned null")
    }

    /// Unmaps `n` bytes mapped by `map(n)`.
    /// Example: `unmap(map(4096), 4096)` returns the page.
    pub(super) fn unmap(p: NonNull<u8>, n: usize) {
        // SAFETY: `p`/`n` describe one mapping made by `map`, no longer used.
        unsafe { munmap(p.as_ptr().cast::<c_void>(), n) };
    }
}

/// Other systems: the allocator's zeroed memory (`alloc_zeroed`).
#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
mod pages {
    use std::alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error};
    use std::ptr::NonNull;

    /// Alignment of every block: enough for any `ZeroBits` type.
    const ALIGN: usize = 16;

    /// `n > 0` zero bytes from `alloc_zeroed`.
    /// Example: `map(4096)` -> pointer to 4096 zero bytes.
    pub(super) fn map(n: usize) -> NonNull<u8> {
        let layout = Layout::from_size_align(n, ALIGN).unwrap();
        // SAFETY: `layout` has a non-zero size.
        NonNull::new(unsafe { alloc_zeroed(layout) }).unwrap_or_else(|| handle_alloc_error(layout))
    }

    /// Frees a block of `n` bytes from `map(n)`.
    /// Example: `unmap(map(4096), 4096)`.
    pub(super) fn unmap(p: NonNull<u8>, n: usize) {
        // SAFETY: `p` was allocated by `map(n)` with this layout.
        unsafe { dealloc(p.as_ptr(), Layout::from_size_align(n, ALIGN).unwrap()) };
    }
}
