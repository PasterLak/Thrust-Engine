use crate::arguments::bad;
use crate::project::Setup;
use serde_json::Value;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_ecs::{Entity, World};
use thrust_reflect::ComponentType;

pub(crate) struct Scene<'a> {
    pub setup: &'a Setup,
    pub world: &'a World,
}

pub(crate) fn unknown_path(component: &str, path: &[&str], kind: &str) -> Error {
    Error::new(
        "agent.unknown_path",
        format_args!("{component} has no {}, it is {kind}", path.join(".")),
    )
}

impl Scene<'_> {
    pub fn select(&self, selector: &str) -> Result<Entity> {
        if let Ok(entity) = selector.parse::<Entity>() {
            return if self.world.contains(entity) {
                Ok(entity)
            } else {
                Err(Error::new(
                    "agent.dead_entity",
                    format_args!("entity {selector} does not exist"),
                ))
            };
        }
        let component = self.setup.registry.find_component(selector)?;
        let mut holders = self
            .world
            .entities()
            .filter(|&entity| (component.has)(self.world, entity));
        match (holders.next(), holders.next()) {
            (Some(entity), None) => Ok(entity),
            (None, _) => Err(Error::new(
                "agent.no_entity",
                format_args!("no entity has {selector}"),
            )),
            _ => Err(Error::new(
                "agent.many_entities",
                format_args!("several entities have {selector}, name one by its id"),
            )),
        }
    }

    pub fn center(&self, selector: &str) -> Result<Vec3> {
        let entity = self.select(selector)?;
        self.setup
            .bounds_of(self.world, entity)
            .map(|bounds| bounds.center)
            .ok_or_else(|| {
                Error::new(
                    "agent.no_position",
                    format_args!("{selector} has no position, Setup::bounds tells where entities are"),
                )
            })
    }

    pub fn component_value(
        &self,
        entity: Entity,
        component: &ComponentType,
        path: &[&str],
    ) -> Result<Option<Value>> {
        if !(component.has)(self.world, entity) {
            return Ok(None);
        }
        (component.pick)(self.world, entity, path)
            .map(Some)
            .ok_or_else(|| unknown_path(component.name, path, &(component.kind)()))
    }

    pub fn value(&self, head: &str, path: &[&str]) -> Result<Value> {
        let registry = &self.setup.registry;
        if let Ok(resource) = registry.find_resource(head) {
            return (resource.pick)(self.world, &[])
                .ok_or_else(|| Error::new("agent.no_resource", format_args!("{head} is not in the world")))
                .and_then(|_| {
                    (resource.pick)(self.world, path)
                        .ok_or_else(|| unknown_path(head, path, &(resource.kind)()))
                });
        }
        let entity = self.select(head)?;
        let own = registry.find_component(head).ok();
        if let Some(own) = own
            && let Some(value) = (own.pick)(self.world, entity, path)
        {
            return Ok(value);
        }
        let Some((name, rest)) = path.split_first() else {
            return Err(bad(format_args!(
                "{head} needs a component, like {head}.Position"
            )));
        };
        let component = registry.find_component(name)?;
        self.component_value(entity, component, rest)?
            .ok_or_else(|| Error::new("agent.no_component", format_args!("{head} has no {name}")))
    }
}
