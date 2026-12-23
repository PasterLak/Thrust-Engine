use crate::arguments::{Arguments, bad};
use crate::project::Project;
use crate::session::Session;
use serde_json::{Map, Value, json};
use thrust_core::Result;
use thrust_ecs::{Entity, World};
use thrust_reflect::Registry;

fn fields<'a>(arguments: &Arguments<'a>, name: &str) -> Result<Option<&'a Map<String, Value>>> {
    arguments
        .get(name)
        .map(|value| {
            value
                .as_object()
                .ok_or_else(|| bad(format_args!("{name} must be an object of type names and values")))
        })
        .transpose()
}

fn set(registry: &Registry, world: &mut World, entity: Entity, values: &Map<String, Value>) -> Result<()> {
    let mut before = Vec::with_capacity(values.len());
    for (name, value) in values {
        let outcome = registry.find_component(name).and_then(|component| {
            let old = (component.pick)(world, entity, &[]);
            (component.patch)(world, entity, value).map(|()| (component, old))
        });
        match outcome {
            Ok(entry) => before.push(entry),
            Err(error) => {
                for (component, old) in before.into_iter().rev() {
                    match old {
                        Some(old) => (component.patch)(world, entity, &old)?,
                        None => (component.remove)(world, entity)?,
                    }
                }
                return Err(error);
            }
        }
    }
    Ok(())
}

impl<P: Project> Session<P> {
    pub(crate) fn change(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let answer = self.apply_change(project, arguments);
        self.record_edit(arguments.0);
        answer
    }

    pub(crate) fn apply_change(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        if let Some(values) = fields(arguments, "spawn")? {
            for (name, value) in values {
                (self.setup.registry.find_component(name)?.check)(value)?;
            }
            let world = project.world();
            let entity = world.spawn(())?;
            if let Err(error) = set(&self.setup.registry, world, entity, values) {
                world.despawn(entity);
                return Err(error);
            }
            return Ok(json!({ "id": format!("{entity:?}") }));
        }
        if let Some(values) = fields(arguments, "resource")? {
            let world = project.world();
            for (name, value) in values {
                (self.setup.registry.find_resource(name)?.patch)(world, value)?;
            }
            return Ok(json!({ "changed": values.len() }));
        }
        let selector = arguments.text("entity")?.ok_or_else(|| {
            bad("change needs spawn, resource, or entity with set, remove, parent or despawn")
        })?;
        let entity = self.scene(project).select(selector)?;
        let registry = &self.setup.registry;
        let world = project.world();
        if arguments.get("despawn").and_then(Value::as_bool) == Some(true) {
            let before = world.len();
            world.despawn(entity);
            return Ok(json!({ "despawned": before - world.len() }));
        }
        let removed = arguments.texts("remove")?;
        let removed = removed
            .iter()
            .map(|name| registry.find_component(name))
            .collect::<Result<Vec<_>>>()?;
        let parent = arguments.text("parent")?;
        let values = fields(arguments, "set")?;
        if removed.is_empty() && parent.is_none() && values.is_none() {
            return Err(bad("nothing to change, give set, remove, parent or despawn"));
        }
        if let Some(values) = values {
            set(registry, world, entity, values)?;
        }
        for component in removed {
            (component.remove)(world, entity)?;
        }
        match parent {
            None => {}
            Some("none") => world.set_parent(entity, None)?,
            Some(parent) => {
                let parent = self.scene(project).select(parent)?;
                project.world().set_parent(entity, Some(parent))?;
            }
        }
        Ok(json!({ "id": format!("{entity:?}") }))
    }
}
