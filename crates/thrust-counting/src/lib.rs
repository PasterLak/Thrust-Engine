#![allow(unsafe_code)]

mod bench;
mod harm;

pub use bench::{bench, bench_fresh};
pub use harm::{harm, harm_text};

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

static EVERYWHERE: AtomicUsize = AtomicUsize::new(0);
static FREED: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static HERE: Cell<usize> = const { Cell::new(0) };
    static ALLOWED: Cell<usize> = const { Cell::new(usize::MAX) };
}

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        EVERYWHERE.fetch_add(1, Ordering::Relaxed);
        let _ = HERE.try_with(|here| here.set(here.get() + 1));
        if ALLOWED
            .try_with(|allowed| layout.size() > allowed.get())
            .unwrap_or(false)
        {
            ALLOWED.set(usize::MAX);
            return std::ptr::null_mut();
        }
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        if live > PEAK.load(Ordering::Relaxed) {
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        FREED.fetch_add(1, Ordering::Relaxed);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}

pub fn allocations() -> usize {
    EVERYWHERE.load(Ordering::Relaxed)
}

pub fn allocations_and_frees() -> usize {
    allocations() + FREED.load(Ordering::Relaxed)
}

pub fn allocations_here() -> usize {
    HERE.with(Cell::get)
}

pub fn live_bytes() -> usize {
    LIVE.load(Ordering::Relaxed)
}

pub fn peak_bytes() -> usize {
    PEAK.load(Ordering::Relaxed)
}

pub fn restart_peak() {
    PEAK.store(live_bytes(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_thread_counts_for_itself() {
        let (all, here) = (allocations(), allocations_here());
        drop(std::hint::black_box(Box::new(1)));
        assert_eq!(allocations_here(), here + 1);
        let other = std::thread::spawn(|| {
            let before = allocations_here();
            drop(std::hint::black_box(vec![0; 9]));
            allocations_here() - before
        });
        assert_eq!(other.join().ok(), Some(1));
        assert!(allocations() >= all + 2);
    }
}
