use serde_json::Value;
use thrust_core::{Error, Result};
use thrust_ecs::{Entity, World};
use thrust_reflect::{ComponentType, Registry, ResourceType};

type PatchComponent = fn(&mut World, Entity, &Value) -> Result<()>;
type PatchResource = fn(&mut World, &Value) -> Result<()>;

struct ComponentMove {
    path: &'static str,
    remove: fn(&mut World, Entity) -> Result<()>,
    patch: Option<PatchComponent>,
    rows: Vec<(Entity, Value)>,
}

struct ResourceMove {
    path: &'static str,
    remove: fn(&mut World),
    patch: Option<PatchResource>,
    value: Option<Value>,
}

#[derive(Default)]
pub(crate) struct Migration {
    components: Vec<ComponentMove>,
    resources: Vec<ResourceMove>,
}

fn in_type(path: &str, error: &Error) -> Error {
    Error::new(error.code, format_args!("{path}: {}", error.message))
}

fn move_component(old: &ComponentType, new: Option<&ComponentType>, world: &World) -> Result<ComponentMove> {
    let mut rows = Vec::new();
    for entity in world.entities().filter(|&entity| (old.has)(world, entity)) {
        let value = match new {
            Some(new) => {
                let value = (old.pick)(world, entity, &[]).unwrap_or_default();
                (new.adapt)(&value).map_err(|error| in_type(old.path, &error))?
            }
            None => Value::Null,
        };
        rows.push((entity, value));
    }
    Ok(ComponentMove {
        path: old.path,
        remove: old.remove,
        patch: new.map(|new| new.patch),
        rows,
    })
}

fn move_resource(old: &ResourceType, new: Option<&ResourceType>, world: &World) -> Result<ResourceMove> {
    let value = match (new, (old.pick)(world, &[])) {
        (Some(new), Some(value)) => Some((new.adapt)(&value).map_err(|error| in_type(old.path, &error))?),
        _ => None,
    };
    Ok(ResourceMove {
        path: old.path,
        remove: old.remove,
        patch: new.map(|new| new.patch),
        value,
    })
}

impl Migration {
    pub fn plan(old: &Registry, new: &Registry, world: &World) -> Result<Self> {
        let mut migration = Self::default();
        for before in old.components() {
            let after = new.components().iter().find(|after| after.path == before.path);
            if after.is_none_or(|after| after.shape != before.shape) {
                migration.components.push(move_component(before, after, world)?);
            }
        }
        for before in old.resources() {
            let after = new.resources().iter().find(|after| after.path == before.path);
            if after.is_none_or(|after| after.shape != before.shape) {
                migration.resources.push(move_resource(before, after, world)?);
            }
        }
        Ok(migration)
    }

    fn names(&self, kept: bool) -> Vec<&'static str> {
        let components = self
            .components
            .iter()
            .map(|item| (item.path, item.patch.is_some()));
        let resources = self
            .resources
            .iter()
            .map(|item| (item.path, item.patch.is_some()));
        components
            .chain(resources)
            .filter(|(_, patched)| *patched == kept)
            .map(|(path, _)| path)
            .collect()
    }

    pub fn migrated(&self) -> Vec<&'static str> {
        self.names(true)
    }

    pub fn removed(&self) -> Vec<&'static str> {
        self.names(false)
    }

    pub fn apply(&self, world: &mut World, forget: impl Fn(&str) -> bool) -> Result<()> {
        for item in &self.components {
            for (entity, _) in &item.rows {
                (item.remove)(world, *entity)?;
            }
        }
        self.resources.iter().for_each(|item| (item.remove)(world));
        let gone: Vec<_> = self.names(true).into_iter().chain(self.names(false)).collect();
        world.forget_unused_types(|name| gone.contains(&name) || forget(name));
        for item in &self.components {
            for (entity, value) in item.patch.iter().flat_map(|_| &item.rows) {
                if let Some(patch) = item.patch {
                    patch(world, *entity, value).map_err(|error| in_type(item.path, &error))?;
                }
            }
        }
        for item in &self.resources {
            if let (Some(patch), Some(value)) = (item.patch, &item.value) {
                patch(world, value).map_err(|error| in_type(item.path, &error))?;
            }
        }
        Ok(())
    }
}
