//! Test-only allocator that tracks heap usage per thread (PRX-11).
//!
//! `measure_peak` reports the peak bytes allocated *on the calling thread*
//! above its starting level while the closure / future runs, so parallel tests
//! on other threads don't skew the numbers.
//!
//! [`live_bytes`] is the process-wide count of live heap bytes (QA-06 soak).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};

/// Live heap bytes of the whole process.
static LIVE: AtomicIsize = AtomicIsize::new(0);

/// Live heap bytes of the whole process (every thread).
pub fn live_bytes() -> isize {
    LIVE.load(Ordering::Relaxed)
}

pub struct TrackingAlloc;

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static CURRENT: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn record(delta: isize) {
    LIVE.fetch_add(delta, Ordering::Relaxed);
    let _ = ENABLED.try_with(|e| {
        if e.get() {
            let _ = CURRENT.try_with(|c| {
                let now = c.get() + delta;
                c.set(now);
                let _ = PEAK.try_with(|p| {
                    if now > p.get() {
                        p.set(now);
                    }
                });
            });
        }
    });
}

unsafe impl GlobalAlloc for TrackingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            record(layout.size() as isize);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        record(-(layout.size() as isize));
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = System.realloc(ptr, layout, new_size);
        if !p.is_null() {
            record(new_size as isize - layout.size() as isize);
        }
        p
    }
}

/// Start tracking on this thread from zero.
pub fn start() {
    CURRENT.with(|c| c.set(0));
    PEAK.with(|p| p.set(0));
    ENABLED.with(|e| e.set(true));
}

/// Stop tracking and return the peak bytes allocated since [`start`].
pub fn stop() -> usize {
    ENABLED.with(|e| e.set(false));
    PEAK.with(|p| p.get().max(0) as usize)
}
