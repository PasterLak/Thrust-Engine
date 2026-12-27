use crate::Reflect;
use crate::layout::layout_of;
use serde_json::Value;
use std::any::{TypeId, type_name};
use std::hash::{DefaultHasher, Hash, Hasher};
use thrust_core::{Error, Result};
use thrust_ecs::{Codecs, Component, Entity, Resource, Storage, World};

pub struct ComponentType {
    pub name: &'static str,
    pub path: &'static str,
    pub size: usize,
    pub shape: u64,
    pub kind: fn() -> String,
    pub has: fn(&World, Entity) -> bool,
    pub pick: fn(&World, Entity, &[&str]) -> Option<Value>,
    pub patch: fn(&mut World, Entity, &Value) -> Result<()>,
    pub check: fn(&Value) -> Result<()>,
    pub adapt: fn(&Value) -> Result<Value>,
    pub remove: fn(&mut World, Entity) -> Result<()>,
}

pub struct ResourceType {
    pub name: &'static str,
    pub path: &'static str,
    pub shape: u64,
    pub kind: fn() -> String,
    pub pick: fn(&World, &[&str]) -> Option<Value>,
    pub patch: fn(&mut World, &Value) -> Result<()>,
    pub adapt: fn(&Value) -> Result<Value>,
    pub remove: fn(&mut World),
}

#[derive(Default)]
pub struct Registry {
    components: Vec<ComponentType>,
    resources: Vec<ResourceType>,
    codecs: Codecs,
}

pub fn short_name(path: &'static str) -> &'static str {
    let end = path.find('<').unwrap_or(path.len());
    let start = path[..end].rfind("::").map_or(0, |index| index + 2);
    &path[start..]
}

fn shape_id<T: Reflect>(extra: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    (TypeId::of::<T>(), T::shape(), extra).hash(&mut hasher);
    hasher.finish()
}

fn adapted<T: Reflect>(value: &Value) -> Result<Value> {
    T::adapt(Some(value)).map(|value| value.show())
}

fn find<'a, T>(
    items: &'a [T],
    names: fn(&T) -> (&'static str, &'static str),
    wanted: &str,
    group: &str,
) -> Result<&'a T> {
    let matches = |item: &&T| {
        let (name, path) = names(item);
        name == wanted || path == wanted
    };
    let mut found = items.iter().filter(matches);
    match (found.next(), found.next()) {
        (Some(item), None) => Ok(item),
        (Some(_), Some(_)) => {
            let paths: Vec<_> = items.iter().filter(matches).map(|item| names(item).1).collect();
            Err(Error::new(
                "reflect.ambiguous_name",
                format_args!("{wanted} is one of {}", paths.join(", ")),
            ))
        }
        _ => {
            let known: Vec<_> = items.iter().map(|item| names(item).0).collect();
            Err(Error::new(
                "reflect.unknown_type",
                format_args!("no {group} is called {wanted}, only {}", known.join(", ")),
            ))
        }
    }
}

impl Registry {
    pub fn component<T: Component + Reflect>(&mut self) -> &mut Self {
        let path = type_name::<T>();
        if self.components.iter().any(|known| known.path == path) {
            return self;
        }
        self.codecs.component_with::<T>(layout_of(), T::encode, T::decode);
        self.components.push(ComponentType {
            name: short_name(path),
            path,
            size: size_of::<T>(),
            shape: shape_id::<T>((T::STORAGE == Storage::Sparse, T::TRACK_EACH)),
            kind: T::kind,
            has: |world, entity| world.get::<T>(entity).is_some(),
            pick: |world, entity, path| world.get::<T>(entity)?.pick(path),
            patch: |world, entity, value| match world.get_mut::<T>(entity) {
                Some(mut component) => component.patch(value),
                None => world.insert(entity, T::parse(value)?),
            },
            check: |value| T::parse(value).map(|_| ()),
            adapt: adapted::<T>,
            remove: |world, entity| world.remove::<T>(entity),
        });
        self
    }

    pub fn resource<T: Resource + Reflect>(&mut self) -> &mut Self {
        let path = type_name::<T>();
        if self.resources.iter().any(|known| known.path == path) {
            return self;
        }
        self.codecs.resource_with::<T>(layout_of(), T::encode, T::decode);
        self.resources.push(ResourceType {
            name: short_name(path),
            path,
            shape: shape_id::<T>(()),
            kind: T::kind,
            pick: |world, path| world.resource::<T>()?.pick(path),
            patch: |world, value| {
                if let Some(mut resource) = world.resource_mut::<T>() {
                    return resource.patch(value);
                }
                world.insert_resource(T::parse(value)?);
                Ok(())
            },
            adapt: adapted::<T>,
            remove: |world| {
                world.remove_resource::<T>();
            },
        });
        self
    }

    pub fn components(&self) -> &[ComponentType] {
        &self.components
    }

    pub fn resources(&self) -> &[ResourceType] {
        &self.resources
    }

    pub fn same_shapes(&self, other: &Self) -> bool {
        let components = |registry: &Self| -> Vec<_> {
            let types = registry.components.iter();
            types.map(|item| (item.path, item.shape)).collect()
        };
        let resources = |registry: &Self| -> Vec<_> {
            let types = registry.resources.iter();
            types.map(|item| (item.path, item.shape)).collect()
        };
        components(self) == components(other) && resources(self) == resources(other)
    }

    pub fn codecs(&self) -> &Codecs {
        &self.codecs
    }

    pub fn find_component(&self, name: &str) -> Result<&ComponentType> {
        find(&self.components, |item| (item.name, item.path), name, "component")
    }

    pub fn find_resource(&self, name: &str) -> Result<&ResourceType> {
        find(&self.resources, |item| (item.name, item.path), name, "resource")
    }
}
