use crate::context::Context;
use crate::failed;
use crate::latency::{Slots, sleep_until};
use crate::swapchain::Swapchain;
use crate::watch::{Pending, WatchHandle, locked};
use ash::vk;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;
use thrust_core::{Error, Result};

const JOBS: usize = 4;
const PATIENCE: u64 = 2_000_000_000;

#[derive(Clone, Copy)]
pub(crate) struct Picture {
    pub index: u32,
    pub id: u64,
}

pub(crate) struct Job {
    pub chain: Arc<Swapchain>,
    pub generated: Option<Picture>,
    pub real: Picture,
    pub done: u64,
    pub input: Instant,
    pub interval: f32,
    pub watch: Option<WatchHandle>,
}

struct State {
    jobs: VecDeque<Job>,
    busy: bool,
    stopped: bool,
    problem: Option<Error>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

pub(crate) struct Presenter {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    pub done: vk::Semaphore,
    pub value: u64,
}

struct Shower {
    device: ash::Device,
    queue: vk::Queue,
    done: vk::Semaphore,
    slots: Slots,
}

pub(crate) fn create_timeline(context: &Context) -> Result<vk::Semaphore> {
    let mut kind = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
    let info = vk::SemaphoreCreateInfo::default().push_next(&mut kind);
    unsafe { context.device.create_semaphore(&info, None) }.map_err(failed("create semaphore"))
}

pub(crate) fn wait_timeline(
    device: &ash::Device,
    semaphore: vk::Semaphore,
    value: u64,
    patience: u64,
) -> std::result::Result<(), vk::Result> {
    let (semaphores, values) = ([semaphore], [value]);
    let info = vk::SemaphoreWaitInfo::default()
        .semaphores(&semaphores)
        .values(&values);
    unsafe { device.wait_semaphores(&info, patience) }
}

impl Shower {
    fn show(&mut self, job: &Job) -> Result<()> {
        wait_timeline(&self.device, self.done, job.done, PATIENCE).map_err(failed("wait for picture"))?;
        let times = self
            .slots
            .next(Instant::now(), job.interval, job.generated.is_some());
        let pictures = [job.generated, Some(job.real)];
        for (index, (picture, at)) in pictures.into_iter().zip(times).enumerate() {
            let Some(picture) = picture else { continue };
            sleep_until(at);
            job.chain.present(self.queue, picture.index, Some(picture.id))?;
            if let Some(watch) = &job.watch {
                watch.expect(Pending {
                    chain: job.chain.raw,
                    id: picture.id,
                    input: job.input,
                    generated: index == 0,
                });
            }
        }
        Ok(())
    }
}

impl Shared {
    fn run(&self, shower: &mut Shower) {
        let mut state = locked(&self.state);
        loop {
            let Some(job) = state.jobs.pop_front() else {
                if state.stopped {
                    return;
                }
                state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            state.busy = true;
            drop(state);
            let outcome = shower.show(&job);
            drop(job);
            state = locked(&self.state);
            state.busy = false;
            state.problem = state.problem.take().or(outcome.err());
            self.changed.notify_all();
        }
    }
}

impl Presenter {
    pub fn new(context: &Context, queue: vk::Queue) -> Result<Self> {
        let done = create_timeline(context)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                jobs: VecDeque::with_capacity(JOBS),
                busy: false,
                stopped: false,
                problem: None,
            }),
            changed: Condvar::new(),
        });
        let mut shower = Shower {
            device: context.device.clone(),
            queue,
            done,
            slots: Slots::new(Instant::now()),
        };
        let own = shared.clone();
        let thread = std::thread::Builder::new()
            .name("presenter".into())
            .spawn(move || own.run(&mut shower))
            .map_err(Error::wrap("gpu.thread", "presenter"))?;
        Ok(Self {
            shared,
            thread: Some(thread),
            done,
            value: 0,
        })
    }

    pub fn push(&self, job: Job) -> Result<()> {
        let mut state = locked(&self.shared.state);
        while state.jobs.len() >= JOBS {
            state = self
                .shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.jobs.push_back(job);
        self.shared.changed.notify_all();
        state.problem.take().map_or(Ok(()), Err)
    }

    pub fn drain(&self) {
        let mut state = locked(&self.shared.state);
        while state.busy || !state.jobs.is_empty() {
            state = self
                .shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    pub fn destroy(mut self, context: &Context) {
        locked(&self.shared.state).stopped = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe { context.device.destroy_semaphore(self.done, None) };
    }
}
