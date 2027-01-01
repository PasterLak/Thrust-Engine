use std::path::PathBuf;
use thrust_core::math::Vec3;
use thrust_core::{Error, MemoryReport, Result};
use thrust_ecs::{Component, Entity, Resource, World};
use thrust_reflect::{Reflect, Registry};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: Vec3,
    pub forward: Vec3,
    pub vertical_fov: f32,
    pub aspect: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub center: Vec3,
    pub radius: f32,
}

pub struct Picture {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

pub trait Project {
    type Input: Reflect + Default;

    fn world(&mut self) -> &mut World;
    fn step(&mut self, input: &Self::Input) -> Result<()>;

    fn restored(&mut self) -> Result<()> {
        Ok(())
    }

    fn camera(&mut self) -> Option<Camera> {
        None
    }

    fn picture(&mut self) -> Result<Picture> {
        Err(Error::new(
            "agent.no_picture",
            "this project draws nothing, ask for the view instead",
        ))
    }

    fn systems(&mut self) -> Vec<&'static str> {
        Vec::new()
    }

    fn measures(&mut self) -> Vec<(&'static str, f64)> {
        Vec::new()
    }

    fn memory(&mut self, _report: &mut MemoryReport) {}
}

type FindBounds = Box<dyn Fn(&World, Entity) -> Option<Bounds>>;

pub struct Setup {
    pub name: String,
    pub step_seconds: f32,
    pub running: bool,
    pub folder: PathBuf,
    pub registry: Registry,
    bounds: Vec<FindBounds>,
    pub(crate) notes: Vec<(&'static str, &'static str)>,
}

impl Setup {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            step_seconds: 1.0 / 60.0,
            running: false,
            folder: PathBuf::from(".cache/agent"),
            registry: Registry::default(),
            bounds: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn component<T: Component + Reflect>(mut self) -> Self {
        self.registry.component::<T>();
        self
    }

    pub fn resource<T: Resource + Reflect>(mut self) -> Self {
        self.registry.resource::<T>();
        self
    }

    pub fn bounds<T: Component>(mut self, bounds: fn(&T) -> Bounds) -> Self {
        self.bounds
            .push(Box::new(move |world, entity| world.get::<T>(entity).map(bounds)));
        self
    }

    pub fn notes(mut self, notes: &[(&'static str, &'static str)]) -> Self {
        self.notes.extend_from_slice(notes);
        self
    }

    pub(crate) fn has_path(&self, path: &str) -> bool {
        let (owner, field) = path.split_once('.').unwrap_or((path, ""));
        let component = self.registry.find_component(owner).map(|found| (found.kind)());
        let kind = component.or_else(|_| self.registry.find_resource(owner).map(|found| (found.kind)()));
        kind.is_ok_and(|kind| {
            field.is_empty() || {
                let mut names = kind.trim_matches(['{', '}']).split(", ");
                names.any(|name| name.strip_prefix(field).is_some_and(|rest| rest.starts_with(':')))
            }
        })
    }

    pub(crate) fn bounds_of(&self, world: &World, entity: Entity) -> Option<Bounds> {
        self.bounds.iter().find_map(|bounds| bounds(world, entity))
    }
}
