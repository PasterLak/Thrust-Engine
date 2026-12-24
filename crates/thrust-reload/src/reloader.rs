use crate::migrate::Migration;
use crate::module::{load, remove_old_copies};
use crate::project::Exports;
use crate::watch::Watch;
use std::path::Path;
use thrust_core::{Error, Result};
use thrust_ecs::{Schedule, World};
use thrust_jobs::Jobs;
use thrust_reflect::Registry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reload {
    pub number: u32,
    pub migrated: Vec<&'static str>,
    pub removed: Vec<&'static str>,
}

pub struct Reloader {
    watch: Watch,
    exports: &'static Exports,
    types: Registry,
    schedule: Option<Schedule>,
    host_types: Vec<&'static str>,
    number: u32,
}

fn is_engine_type(name: &str) -> bool {
    let first = name.split("::").next().unwrap_or(name);
    !name.contains('<')
        && env!("THRUST_ENGINE_CRATES")
            .split(',')
            .any(|known| known == first)
}

fn is_registered(name: &str, types: &Registry) -> bool {
    types.components().iter().any(|item| item.path == name)
        || types.resources().iter().any(|item| item.path == name)
}

fn require_registered<'a>(names: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut names: Vec<_> = names.collect();
    if names.is_empty() {
        return Ok(());
    }
    names.sort_unstable();
    Err(Error::new(
        "reload.unregistered_type",
        format_args!(
            "register these types in Project::types, their layout cannot be checked otherwise: {}",
            names.join(", ")
        ),
    ))
}

fn rehearse(exports: &Exports, types: &Registry) -> Result<()> {
    let mut world = World::default();
    exports.builder()?.build(&mut world)?;
    let known = world.known_types();
    let names = known.iter().map(|known| known.name);
    require_registered(names.filter(|name| !is_engine_type(name) && !is_registered(name, types)))
}

impl Reloader {
    pub fn open(library: &Path, world: &mut World) -> Result<Self> {
        remove_old_copies(library);
        let watch = Watch::new(library.into());
        let exports = load(library)?;
        let types = exports.registry()?;
        rehearse(exports, &types)?;
        let host_types = world.known_types().iter().map(|known| known.name).collect();
        exports.begin(world)?;
        Ok(Self {
            watch,
            schedule: Some(exports.builder()?.build(world)?),
            exports,
            types,
            host_types,
            number: 0,
        })
    }

    pub fn poll(&mut self, world: &mut World) -> Result<Option<Reload>> {
        if !self.watch.changed() {
            return Ok(None);
        }
        self.reload(world).map(Some)
    }

    pub fn reload(&mut self, world: &mut World) -> Result<Reload> {
        let exports = load(&self.watch.path)?;
        let types = exports.registry()?;
        rehearse(exports, &types)?;
        let (old, host_types) = (&self.types, &self.host_types);
        let is_foreign =
            |name: &str| !is_engine_type(name) && !host_types.contains(&name) && !is_registered(name, old);
        let known = world.known_types();
        let live = known.iter().filter(|known| known.live).map(|known| known.name);
        require_registered(live.filter(|name| is_foreign(name)))?;
        let migration = Migration::plan(old, &types, world)?;
        self.schedule = None;
        migration.apply(world, is_foreign)?;
        self.schedule = Some(exports.builder()?.build(world)?);
        self.exports = exports;
        self.types = types;
        self.number += 1;
        Ok(Reload {
            number: self.number,
            migrated: migration.migrated(),
            removed: migration.removed(),
        })
    }

    pub fn run(&mut self, world: &mut World, jobs: &Jobs) -> Result<()> {
        let schedule = self.schedule.as_mut().ok_or_else(|| {
            Error::new(
                "reload.stopped",
                "the last reload failed while it changed the world, restart the host",
            )
        })?;
        schedule.run(world, jobs)
    }

    pub fn system_names(&mut self) -> Vec<&'static str> {
        let schedule = self.schedule.iter_mut();
        schedule.flat_map(Schedule::system_names).collect()
    }

    pub fn types(&self) -> &Registry {
        &self.types
    }

    pub fn registry(&self) -> Result<Registry> {
        self.exports.registry()
    }
}
