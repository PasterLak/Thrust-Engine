use super::programs::{Parts, Program, begin, link_result};
use super::{Device, WEB};
use glow::HasContext;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

const STACK: usize = 8 << 20;
const SPARE_CORES: usize = 1;

pub(super) enum Stage {
    Waiting([String; 2]),
    InWork,
    Built(Result<Parts, String>),
    Gone,
}

pub(super) struct Slot {
    stage: Mutex<Stage>,
    built: Condvar,
}

struct Work {
    slots: Vec<Arc<Slot>>,
    next: AtomicUsize,
    busy: AtomicUsize,
    stop: AtomicBool,
}

pub(crate) struct Crew {
    work: Arc<Work>,
    threads: Vec<JoinHandle<()>>,
}

impl Slot {
    pub fn new(source: [String; 2]) -> Arc<Self> {
        Arc::new(Self {
            stage: Mutex::new(Stage::Waiting(source)),
            built: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_waiting(&self) -> bool {
        matches!(*self.lock(), Stage::Waiting(_))
    }

    fn claim(&self) -> Option<[String; 2]> {
        let mut stage = self.lock();
        match std::mem::replace(&mut *stage, Stage::InWork) {
            Stage::Waiting(source) => Some(source),
            other => {
                *stage = other;
                None
            }
        }
    }

    pub fn take(&self) -> Stage {
        let stage = self.lock();
        let mut stage = self
            .built
            .wait_while(stage, |stage| matches!(stage, Stage::InWork))
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *stage, Stage::Gone)
    }

    fn put(&self, parts: Result<Parts, String>) {
        *self.lock() = Stage::Built(parts);
        self.built.notify_all();
    }
}

impl Work {
    fn run(&self, gl: &glow::Context) {
        while !self.stop.load(Ordering::Relaxed) {
            let Some(slot) = self.slots.get(self.next.fetch_add(1, Ordering::Relaxed)) else {
                return;
            };
            let Some(source) = slot.claim() else {
                continue;
            };
            let parts = begin(gl, &source).and_then(|parts| link_result(gl, parts));
            unsafe { gl.finish() };
            slot.put(parts);
        }
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        self.work.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Device {
    pub fn hire<'a>(&self, most: usize, programs: impl Iterator<Item = &'a Program>) -> Option<Crew> {
        if WEB || !self.can.mesa {
            return None;
        }
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let work = Arc::new(Work {
            slots: programs.map(|program| program.slot.clone()).collect(),
            next: AtomicUsize::new(0),
            busy: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
        });
        let mut threads = Vec::new();
        for _ in 0..most.min(cores.saturating_sub(SPARE_CORES)) {
            let Ok(Some(helper)) = self.context.helper() else {
                break;
            };
            let work = work.clone();
            work.busy.fetch_add(1, Ordering::Relaxed);
            let body = move || {
                match helper.begin() {
                    Ok(context) => work.run(&super::functions(&context)),
                    Err(error) => thrust_platform::log(&error.to_string()),
                }
                if work.busy.fetch_sub(1, Ordering::AcqRel) == 1 {
                    thrust_platform::return_free_memory();
                }
            };
            let thread = std::thread::Builder::new()
                .name("shaders".into())
                .stack_size(STACK);
            threads.extend(thread.spawn(body));
        }
        (!threads.is_empty()).then_some(Crew { work, threads })
    }
}
