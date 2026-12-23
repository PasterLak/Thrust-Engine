use crate::Jobs;
use crate::latch::{Latch, PanicSlot};
use crate::pool::{Header, Seat, Task};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};

#[repr(align(128))]
struct Cursor(AtomicUsize);

#[repr(C)]
struct Loop<'a, F> {
    header: Header,
    latch: Latch,
    count: usize,
    grain: usize,
    body: &'a F,
    panic: PanicSlot,
    next: Cursor,
}

impl<F: Fn(Range<usize>) + Sync> Loop<'_, F> {
    fn drain(&self) {
        let chunks = self.count.div_ceil(self.grain);
        let finished = self.panic.guard(|| {
            loop {
                let chunk = self.next.0.fetch_add(1, Ordering::Relaxed);
                if chunk >= chunks {
                    break;
                }
                let start = chunk * self.grain;
                (self.body)(start..start + self.grain.min(self.count - start));
            }
        });
        if !finished {
            self.next.0.store(chunks, Ordering::Relaxed);
        }
    }

    unsafe fn help(header: *const Header, _: usize, seat: &Seat<'_>) {
        let state = header.cast::<Self>();
        unsafe {
            (*state).drain();
            seat.release(&raw const (*state).latch);
        }
    }
}

struct Pointer<T>(*mut T);

unsafe impl<T: Send> Sync for Pointer<T> {}

impl<T> Pointer<T> {
    unsafe fn at(&self, index: usize) -> *mut T {
        unsafe { self.0.add(index) }
    }
}

impl Jobs {
    pub fn for_each_range(&self, count: usize, grain: usize, body: impl Fn(Range<usize>) + Sync) {
        let grain = grain.max(1);
        let chunks = count.div_ceil(grain);
        let entered = if chunks > 1 { self.enter() } else { None };
        let Some(entered) = entered else {
            for chunk in 0..chunks {
                let start = chunk * grain;
                body(start..start + grain.min(count - start));
            }
            return;
        };
        run_loop(&entered.seat, self.workers(), count, grain, &body);
    }

    pub fn for_each_chunk<T: Send>(
        &self,
        items: &mut [T],
        grain: usize,
        body: impl Fn(usize, &mut [T]) + Sync,
    ) {
        let count = items.len();
        let items = Pointer(items.as_mut_ptr());
        self.for_each_range(count, grain, |range| {
            let part = unsafe { std::slice::from_raw_parts_mut(items.at(range.start), range.len()) };
            body(range.start, part);
        });
    }

    pub fn reduce<R: Send>(
        &self,
        count: usize,
        grain: usize,
        scratch: &mut Vec<R>,
        map: impl Fn(Range<usize>) -> R + Sync,
        combine: impl FnMut(R, R) -> R,
    ) -> Option<R> {
        let grain = grain.max(1);
        let chunks = count.div_ceil(grain);
        scratch.clear();
        scratch.reserve(chunks);
        let results = Pointer(scratch.as_mut_ptr());
        self.for_each_range(count, grain, |range| {
            let index = range.start / grain;
            let result = map(range);
            unsafe { results.at(index).write(result) };
        });
        unsafe { scratch.set_len(chunks) };
        scratch.drain(..).reduce(combine)
    }
}

fn run_loop<F: Fn(Range<usize>) + Sync>(
    seat: &Seat<'_>,
    workers: usize,
    count: usize,
    grain: usize,
    body: &F,
) {
    let helpers = (workers - 1).min(count.div_ceil(grain) - 1);
    let state = Loop {
        header: Header { run: Loop::<F>::help },
        latch: Latch::new(helpers),
        count,
        grain,
        body,
        panic: PanicSlot::default(),
        next: Cursor(AtomicUsize::new(0)),
    };
    let shared = &raw const state;
    for _ in 0..helpers {
        let task = Task {
            header: shared.cast(),
            index: 0,
        };
        if !seat.push(task) {
            unsafe { seat.release(&raw const (*shared).latch) };
        }
    }
    unsafe {
        (*shared).drain();
        seat.work_until(&(*shared).latch);
    }
    state.panic.resume();
}
