use crate::JobsError;
use crate::latch::Latch;
use crate::sleep::Sleep;
use crossbeam_deque::{Steal, Stealer, Worker};
use std::cell::Cell;
use std::hint::spin_loop;
use std::marker::PhantomData;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

const QUEUE_LIMIT: usize = 64;
const SPIN_ROUNDS: u32 = 32;
const YIELD_ROUNDS: u32 = 8;
const SPINS_PER_ROUND: u32 = 32;

pub(crate) struct Header {
    pub run: unsafe fn(*const Header, usize, &Seat<'_>),
}

#[derive(Clone, Copy)]
pub(crate) struct Task {
    pub header: *const Header,
    pub index: usize,
}

unsafe impl Send for Task {}

#[repr(align(128))]
struct Lane {
    queue: Worker<Task>,
    stealer: Stealer<Task>,
    taken: AtomicBool,
}

unsafe impl Sync for Lane {}

impl Lane {
    fn new() -> Self {
        let queue = Worker::new_lifo();
        Self {
            stealer: queue.stealer(),
            queue,
            taken: AtomicBool::new(false),
        }
    }

    fn register_thief(&self) {
        debug_assert!(self.queue.is_empty());
        let _ = self.stealer.steal();
    }
}

struct Shared {
    lanes: Box<[Lane]>,
    sleep: Sleep,
    stop: Latch,
}

thread_local! {
    static CURRENT: Cell<(*const Shared, usize)> = const { Cell::new((ptr::null(), 0)) };
}

#[derive(Clone, Copy, Debug)]
pub struct JobsConfig {
    pub workers: usize,
    pub guests: usize,
}

impl Default for JobsConfig {
    fn default() -> Self {
        Self {
            workers: thread::available_parallelism().map_or(1, usize::from),
            guests: 2,
        }
    }
}

pub struct Jobs {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Jobs {
    pub fn new(config: JobsConfig) -> Result<Self, JobsError> {
        let guests = config.guests.max(1);
        let spawned = config.workers.max(1) - 1;
        let shared = Arc::new(Shared {
            lanes: (0..guests + spawned).map(|_| Lane::new()).collect(),
            sleep: Sleep::default(),
            stop: Latch::new(1),
        });
        shared.lanes[0].register_thief();
        let mut jobs = Self {
            shared,
            threads: Vec::with_capacity(spawned),
        };
        for index in 0..spawned {
            let shared = jobs.shared.clone();
            let thread = thread::Builder::new()
                .name(format!("thrust-job-{index}"))
                .spawn(move || {
                    CURRENT.set((Arc::as_ptr(&shared), guests + index));
                    shared.lanes[guests + index].register_thief();
                    Seat::new(&shared, guests + index).work_until(&shared.stop);
                })
                .map_err(JobsError::Spawn)?;
            jobs.threads.push(thread);
        }
        Ok(jobs)
    }

    pub fn workers(&self) -> usize {
        self.threads.len() + 1
    }

    pub(crate) fn enter(&self) -> Option<Entered<'_>> {
        if self.threads.is_empty() {
            return None;
        }
        let shared = &*self.shared;
        let previous = CURRENT.get();
        if ptr::eq(previous.0, shared) {
            return Some(Entered {
                seat: Seat::new(shared, previous.1),
                previous: None,
            });
        }
        let guests = shared.lanes.len() - self.threads.len();
        let lane = shared.lanes[..guests]
            .iter()
            .position(|lane| !lane.taken.swap(true, Ordering::Acquire))?;
        CURRENT.set((shared, lane));
        Some(Entered {
            seat: Seat::new(shared, lane),
            previous: Some(previous),
        })
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        unsafe { Latch::release(&self.shared.stop) };
        self.shared.sleep.wake_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

pub(crate) struct Entered<'a> {
    pub seat: Seat<'a>,
    previous: Option<(*const Shared, usize)>,
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        let Some(previous) = self.previous else {
            return;
        };
        let lane = self.seat.lane();
        let left_work = !lane.queue.is_empty();
        CURRENT.set(previous);
        lane.taken.store(false, Ordering::Release);
        if left_work {
            self.seat.shared.sleep.wake_all();
        }
    }
}

pub(crate) struct Seat<'a> {
    shared: &'a Shared,
    index: usize,
    not_send: PhantomData<*const ()>,
}

impl<'a> Seat<'a> {
    fn new(shared: &'a Shared, index: usize) -> Self {
        Self {
            shared,
            index,
            not_send: PhantomData,
        }
    }

    fn lane(&self) -> &Lane {
        &self.shared.lanes[self.index]
    }

    pub fn push(&self, task: Task) -> bool {
        let queue = &self.lane().queue;
        if queue.len() >= QUEUE_LIMIT {
            return false;
        }
        queue.push(task);
        self.shared.sleep.wake_one();
        true
    }

    pub unsafe fn release(&self, latch: *const Latch) {
        if unsafe { Latch::release(latch) } {
            self.shared.sleep.wake_all();
        }
    }

    fn steal(&self) -> Option<Task> {
        let lanes = &self.shared.lanes;
        for step in 1..lanes.len() {
            let victim = &lanes[(self.index + step) % lanes.len()].stealer;
            loop {
                match victim.steal() {
                    Steal::Success(task) => return Some(task),
                    Steal::Empty => break,
                    Steal::Retry => spin_loop(),
                }
            }
        }
        None
    }

    fn has_work(&self) -> bool {
        self.shared.lanes.iter().any(|lane| !lane.stealer.is_empty())
    }

    pub fn work_until(&self, latch: &Latch) {
        while !latch.is_open() {
            if let Some(task) = self.lane().queue.pop().or_else(|| self.search(latch)) {
                unsafe { ((*task.header).run)(task.header, task.index, self) };
            }
        }
    }

    fn search(&self, latch: &Latch) -> Option<Task> {
        let sleep = &self.shared.sleep;
        sleep.start_search();
        let mut round = 0;
        let found = loop {
            if latch.is_open() {
                break None;
            }
            if let Some(task) = self.steal() {
                break Some(task);
            }
            round += 1;
            if round <= SPIN_ROUNDS {
                (0..SPINS_PER_ROUND).for_each(|_| spin_loop());
            } else if round <= SPIN_ROUNDS + YIELD_ROUNDS {
                thread::yield_now();
            } else {
                sleep.wait(latch, || self.has_work());
                round = 0;
            }
        };
        if sleep.end_search() && self.has_work() {
            sleep.wake_one();
        }
        found
    }
}
