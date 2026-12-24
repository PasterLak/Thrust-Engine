use std::panic::{AssertUnwindSafe, catch_unwind};
use thrust_core::{Error, Result};
use thrust_ecs::{System, SystemAccess, World};
use thrust_jobs::Jobs;

pub(crate) fn guard<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|payload| Err(Error::panicked("reload.panic", &*payload)))
}

pub(crate) struct Guarded(Box<dyn System>);

impl Guarded {
    pub fn wrap(system: Box<dyn System>) -> Box<dyn System> {
        Box::new(Self(system))
    }
}

unsafe impl System for Guarded {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn init(&mut self, world: &mut World, access: &mut SystemAccess, seed: u64) -> Result<()> {
        self.0.init(world, access, seed)
    }

    unsafe fn run(&mut self, world: *mut World, jobs: &Jobs, tick: u64) -> Result<()> {
        guard(|| unsafe { self.0.run(world, jobs, tick) })
    }

    fn apply(&mut self, world: &mut World) -> Result<()> {
        guard(|| self.0.apply(world))
    }
}
