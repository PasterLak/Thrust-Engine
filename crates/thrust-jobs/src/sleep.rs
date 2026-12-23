use crate::latch::Latch;
use std::sync::atomic::{AtomicUsize, Ordering, fence};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
pub(crate) struct Sleep {
    searching: AtomicUsize,
    sleeping: AtomicUsize,
    wakes: Mutex<usize>,
    signal: Condvar,
}

impl Sleep {
    fn lock(&self) -> MutexGuard<'_, usize> {
        self.wakes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn start_search(&self) {
        self.searching.fetch_add(1, Ordering::SeqCst);
    }

    pub fn end_search(&self) -> bool {
        self.searching.fetch_sub(1, Ordering::SeqCst) == 1
    }

    pub fn wait(&self, latch: &Latch, has_work: impl Fn() -> bool) {
        self.sleeping.fetch_add(1, Ordering::SeqCst);
        self.searching.fetch_sub(1, Ordering::SeqCst);
        latch.announce_sleep();
        fence(Ordering::SeqCst);
        let ready = latch.is_open() || has_work();
        let mut wakes = self.lock();
        while !ready && *wakes == 0 && !latch.is_open() {
            wakes = self.signal.wait(wakes).unwrap_or_else(PoisonError::into_inner);
        }
        if *wakes > 0 {
            *wakes -= 1;
        } else {
            self.searching.fetch_add(1, Ordering::SeqCst);
            self.sleeping.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub fn wake_one(&self) {
        fence(Ordering::SeqCst);
        if self.searching.load(Ordering::SeqCst) > 0 || self.sleeping.load(Ordering::SeqCst) == 0 {
            return;
        }
        let mut wakes = self.lock();
        if self.sleeping.load(Ordering::SeqCst) > 0 {
            self.searching.fetch_add(1, Ordering::SeqCst);
            self.sleeping.fetch_sub(1, Ordering::SeqCst);
            *wakes += 1;
            drop(wakes);
            self.signal.notify_one();
        }
    }

    pub fn wake_all(&self) {
        let mut wakes = self.lock();
        let sleeping = self.sleeping.load(Ordering::SeqCst);
        self.searching.fetch_add(sleeping, Ordering::SeqCst);
        self.sleeping.fetch_sub(sleeping, Ordering::SeqCst);
        *wakes += sleeping;
        drop(wakes);
        self.signal.notify_all();
    }
}
