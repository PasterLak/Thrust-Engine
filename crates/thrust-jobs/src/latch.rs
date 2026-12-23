use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const OWNER_SLEEPS: usize = 1 << (usize::BITS - 1);

pub(crate) struct Latch(AtomicUsize);

impl Latch {
    pub fn new(count: usize) -> Self {
        Self(AtomicUsize::new(count))
    }

    pub fn is_open(&self) -> bool {
        self.0.load(Ordering::Acquire) & !OWNER_SLEEPS == 0
    }

    pub fn announce_sleep(&self) {
        self.0.fetch_or(OWNER_SLEEPS, Ordering::AcqRel);
    }

    pub unsafe fn release(latch: *const Self) -> bool {
        let before = unsafe { (*latch).0.fetch_sub(1, Ordering::AcqRel) };
        before == OWNER_SLEEPS | 1
    }
}

#[derive(Default)]
pub(crate) struct PanicSlot(Mutex<Option<Box<dyn Any + Send>>>);

impl PanicSlot {
    pub fn guard(&self, work: impl FnOnce()) -> bool {
        let Err(payload) = catch_unwind(AssertUnwindSafe(work)) else {
            return true;
        };
        if let Ok(mut slot) = self.0.lock() {
            slot.get_or_insert(payload);
        }
        false
    }

    pub fn resume(self) {
        if let Ok(Some(payload)) = self.0.into_inner() {
            resume_unwind(payload);
        }
    }
}
