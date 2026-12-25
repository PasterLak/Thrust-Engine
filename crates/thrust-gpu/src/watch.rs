use crate::latency::{Intervals, PresentRecord, Shown};
use ash::{khr, vk};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use thrust_core::{Error, Result};

const PENDING: usize = 16;
const RECORDS: usize = 512;
const PATIENCE: u64 = 20_000_000;
const LONGEST: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
pub(crate) struct Pending {
    pub chain: vk::SwapchainKHR,
    pub id: u64,
    pub input: Instant,
    pub generated: bool,
}

struct State {
    pending: VecDeque<Pending>,
    records: VecDeque<PresentRecord>,
    intervals: Intervals,
    shown: Option<Shown>,
    busy: bool,
    flushing: bool,
    stopped: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Clone)]
pub(crate) struct WatchHandle(Arc<Shared>);

pub(crate) struct Watch {
    handle: WatchHandle,
    thread: Option<JoinHandle<()>>,
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl WatchHandle {
    pub fn expect(&self, pending: Pending) {
        let mut state = locked(&self.0.state);
        if state.pending.len() == PENDING {
            state.pending.pop_front();
        }
        state.pending.push_back(pending);
        self.0.changed.notify_all();
    }

    fn run(&self, waiter: &khr::present_wait::Device) {
        let mut state = locked(&self.0.state);
        loop {
            if state.stopped {
                return;
            }
            let Some(next) = state.pending.pop_front() else {
                state = self.0.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            state.busy = true;
            drop(state);
            let shown = self.follow(waiter, next);
            state = locked(&self.0.state);
            state.busy = false;
            if let Some(at) = shown {
                state.note(next, at);
            }
            self.0.changed.notify_all();
        }
    }

    fn follow(&self, waiter: &khr::present_wait::Device, next: Pending) -> Option<Instant> {
        let start = Instant::now();
        loop {
            match unsafe { waiter.wait_for_present(next.chain, next.id, PATIENCE) } {
                Ok(()) => return Some(Instant::now()),
                Err(vk::Result::TIMEOUT) => {
                    let state = locked(&self.0.state);
                    if state.flushing || state.stopped || start.elapsed() > LONGEST {
                        return None;
                    }
                }
                Err(_) => return None,
            }
        }
    }
}

impl State {
    fn note(&mut self, pending: Pending, at: Instant) {
        let interval = match self.shown {
            Some(before) if before.id + 1 == pending.id => at.duration_since(before.at).as_secs_f32(),
            _ => 0.0,
        };
        if interval > 0.002 {
            self.intervals.push(interval);
        }
        self.shown = Some(Shown {
            id: pending.id,
            at,
            refresh: self.intervals.refresh(),
            interval,
        });
        if self.records.len() == RECORDS {
            self.records.pop_front();
        }
        self.records.push_back(PresentRecord {
            input: pending.input,
            shown: at,
            generated: pending.generated,
        });
    }
}

impl Watch {
    pub fn new(waiter: khr::present_wait::Device) -> Result<Self> {
        let handle = WatchHandle(Arc::new(Shared {
            state: Mutex::new(State {
                pending: VecDeque::with_capacity(PENDING),
                records: VecDeque::with_capacity(RECORDS),
                intervals: Intervals::default(),
                shown: None,
                busy: false,
                flushing: false,
                stopped: false,
            }),
            changed: Condvar::new(),
        }));
        let own = handle.clone();
        let thread = std::thread::Builder::new()
            .name("present watch".into())
            .spawn(move || own.run(&waiter))
            .map_err(Error::wrap("gpu.thread", "present watch"))?;
        Ok(Self {
            handle,
            thread: Some(thread),
        })
    }

    pub fn handle(&self) -> WatchHandle {
        self.handle.clone()
    }

    pub fn refresh(&self) -> Option<f32> {
        locked(&self.handle.0.state).intervals.refresh()
    }

    pub fn await_shown(&self, id: u64) -> Option<Shown> {
        let shared = &self.handle.0;
        let late = |state: &mut State| state.shown.is_some_and(|shown| shown.id < id);
        let (state, _) = shared
            .changed
            .wait_timeout_while(locked(&shared.state), LONGEST, late)
            .unwrap_or_else(PoisonError::into_inner);
        state.shown
    }

    pub fn take(&self, records: &mut Vec<PresentRecord>) {
        records.extend(locked(&self.handle.0.state).records.drain(..));
    }

    pub fn flush(&self) {
        let shared = &self.handle.0;
        let mut state = locked(&shared.state);
        state.pending.clear();
        state.flushing = true;
        while state.busy {
            state = shared.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        state.flushing = false;
        state.shown = None;
        state.intervals = Intervals::default();
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        locked(&self.handle.0.state).stopped = true;
        self.handle.0.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
