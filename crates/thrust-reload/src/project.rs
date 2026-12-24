use crate::guard::{Guarded, guard};
use std::any::TypeId;
use std::hash::{DefaultHasher, Hash, Hasher};
use thrust_core::{Error, Result};
use thrust_ecs::{Schedule, ScheduleBuilder, World};
use thrust_jobs::Jobs;
use thrust_reflect::Registry;

#[derive(Clone, Copy)]
pub struct Project {
    pub types: fn(&mut Registry),
    pub systems: fn(&mut ScheduleBuilder),
    pub start: fn(&mut World) -> Result<()>,
}

impl Project {
    pub fn begin(&self, world: &mut World) -> Result<Schedule> {
        (self.start)(world)?;
        let mut builder = ScheduleBuilder::new();
        (self.systems)(&mut builder);
        builder.build(world)
    }
}

pub struct Exports {
    project: Project,
    pub(crate) types: fn(&Project) -> Result<Registry>,
    pub(crate) systems: fn(&Project) -> Result<ScheduleBuilder>,
    pub(crate) start: fn(&Project, &mut World) -> Result<()>,
}

fn types(project: &Project) -> Result<Registry> {
    guard(|| {
        let mut registry = Registry::default();
        (project.types)(&mut registry);
        Ok(registry)
    })
}

fn systems(project: &Project) -> Result<ScheduleBuilder> {
    guard(|| {
        let mut builder = ScheduleBuilder::new();
        (project.systems)(&mut builder);
        builder.wrap_systems(Guarded::wrap);
        Ok(builder)
    })
}

fn start(project: &Project, world: &mut World) -> Result<()> {
    guard(|| (project.start)(world))
}

impl Exports {
    pub const fn new(project: Project) -> Self {
        Self {
            project,
            types,
            systems,
            start,
        }
    }

    pub(crate) fn registry(&self) -> Result<Registry> {
        (self.types)(&self.project)
    }

    pub(crate) fn builder(&self) -> Result<ScheduleBuilder> {
        (self.systems)(&self.project)
    }

    pub(crate) fn begin(&self, world: &mut World) -> Result<()> {
        (self.start)(&self.project, world)
    }
}

pub fn fingerprint() -> u64 {
    let mut hasher = DefaultHasher::new();
    env!("THRUST_ENGINE_BUILD").hash(&mut hasher);
    TypeId::of::<(World, ScheduleBuilder, Jobs, Registry, Error)>().hash(&mut hasher);
    hasher.finish()
}

#[macro_export]
macro_rules! export {
    ($project:expr) => {
        const _: () = {
            static EXPORTS: $crate::Exports = $crate::Exports::new($project);

            #[unsafe(no_mangle)]
            extern "C" fn thrust_project_build() -> u64 {
                $crate::fingerprint()
            }

            #[unsafe(no_mangle)]
            extern "C" fn thrust_project_exports() -> *const ::std::ffi::c_void {
                (&raw const EXPORTS).cast()
            }
        };
    };
}
