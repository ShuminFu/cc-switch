//! Test-only global allocator that counts allocations of one exact size on
//! the current thread (review B26, CCS-093 AC4).
//!
//! A deep clone of a `serde_json::Value` holding one large string allocates
//! exactly that string's length once. Watching that exact size counts the
//! clones of the body without counting serialization buffers (which grow by
//! `realloc` to other sizes). Only allocations of at least
//! [`MIN_WATCHED_SIZE`] touch the thread-local state, so every other test
//! pays one comparison per allocation.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

pub(crate) const MIN_WATCHED_SIZE: usize = 1024 * 1024;

thread_local! {
    static WATCHED_SIZE: Cell<usize> = const { Cell::new(0) };
    static HITS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

impl CountingAllocator {
    #[inline]
    fn note(size: usize) {
        if size >= MIN_WATCHED_SIZE {
            let _ = WATCHED_SIZE.try_with(|watched| {
                if watched.get() == size {
                    let _ = HITS.try_with(|hits| hits.set(hits.get() + 1));
                }
            });
        }
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        System.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        System.alloc_zeroed(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Counts allocations of exactly `size` bytes made on this thread while the
/// guard lives.
pub(crate) struct ExactSizeAllocations {
    _not_send: std::marker::PhantomData<*const ()>,
}

impl ExactSizeAllocations {
    pub(crate) fn watch(size: usize) -> Self {
        assert!(size >= MIN_WATCHED_SIZE, "watched size below the threshold");
        HITS.with(|hits| hits.set(0));
        WATCHED_SIZE.with(|watched| watched.set(size));
        Self {
            _not_send: std::marker::PhantomData,
        }
    }

    pub(crate) fn count(&self) -> usize {
        HITS.with(Cell::get)
    }
}

impl Drop for ExactSizeAllocations {
    fn drop(&mut self) {
        WATCHED_SIZE.with(|watched| watched.set(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_deep_clones_of_a_large_value() {
        let len = 2 * MIN_WATCHED_SIZE + 7;
        let value = serde_json::json!({ "content": "x".repeat(len) });
        let watch = ExactSizeAllocations::watch(len);
        let one = value.clone();
        assert_eq!(watch.count(), 1);
        let _bytes = serde_json::to_vec(&one).unwrap();
        assert_eq!(watch.count(), 1, "serialization is not a clone");
        let _two = one.clone();
        assert_eq!(watch.count(), 2);
    }
}
