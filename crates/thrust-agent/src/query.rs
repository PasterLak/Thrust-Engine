use crate::arguments::{Arguments, bad};
use crate::condition::Condition;
use crate::listing::{Listing, rounded};
use crate::project::Project;
use crate::scene::Scene;
use crate::session::Session;
use serde_json::{Map, Value, json};
use thrust_core::Result;
use thrust_core::math::Vec3;
use thrust_ecs::Entity;
use thrust_reflect::ComponentType;

const DEFAULT_ROWS: u64 = 20;

fn components<'a>(scene: &Scene<'a>, names: &[&str]) -> Result<Vec<&'a ComponentType>> {
    names
        .iter()
        .map(|name| scene.setup.registry.find_component(name))
        .collect()
}

pub(crate) fn names_of(scene: &Scene<'_>, entity: Entity) -> Vec<&'static str> {
    let known = scene.setup.registry.components().iter();
    known
        .filter(|component| (component.has)(scene.world, entity))
        .map(|component| component.name)
        .collect()
}

fn near(scene: &Scene<'_>, arguments: &Arguments<'_>) -> Result<Option<(Vec3, f32)>> {
    let Some(near) = arguments.get("near") else {
        return Ok(None);
    };
    let near = Arguments(near);
    let center = match near.get("to") {
        Some(Value::String(selector)) => scene.center(selector)?,
        Some(_) => near.numbers("to")?.map(Vec3::from_array).unwrap_or_default(),
        None => return Err(bad("near needs to, an entity or a point, and may have a radius")),
    };
    let radius = near
        .number("radius")?
        .map_or(f32::INFINITY, |radius| radius as f32);
    Ok(Some((center, radius)))
}

impl<P: Project> Session<P> {
    pub(crate) fn query(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let scene = self.scene(project);
        if let Some(name) = arguments.text("resource")? {
            let steps: Vec<_> = name.split('.').collect();
            scene.setup.registry.find_resource(steps[0])?;
            return Ok(json!({ name: scene.value(steps[0], &steps[1..])? }));
        }
        if let Some(selector) = arguments.text("entity")? {
            let entity = scene.select(selector)?;
            let mut row = Map::new();
            row.insert("id".into(), format!("{entity:?}").into());
            let shown = arguments.texts("show")?;
            for component in scene.setup.registry.components() {
                let wanted = shown.is_empty() || shown.contains(&component.name);
                if wanted && let Some(value) = (component.pick)(scene.world, entity, &[]) {
                    row.insert(component.name.into(), value);
                }
            }
            let related = |entity: Entity| Value::from(format!("{entity:?}"));
            if let Some(parent) = scene.world.parent(entity) {
                row.insert("parent".into(), related(parent));
            }
            let children: Vec<_> = scene.world.children(entity).take(20).map(related).collect();
            if !children.is_empty() {
                row.insert("children".into(), children.into());
            }
            return Ok(row.into());
        }
        search(&scene, arguments)
    }
}

fn search(scene: &Scene<'_>, arguments: &Arguments<'_>) -> Result<Value> {
    let wanted = arguments.texts("with")?;
    let with = components(scene, &wanted)?;
    let without = components(scene, &arguments.texts("without")?)?;
    let conditions = Condition::parse_all(&arguments.texts("where")?)?;
    let mut shown = arguments.texts("show")?;
    if shown.is_empty() {
        shown = wanted;
    }
    let shown = shown
        .into_iter()
        .map(|path| {
            let steps: Vec<_> = path.split('.').collect();
            Ok((path, scene.setup.registry.find_component(steps[0])?, steps))
        })
        .collect::<Result<Vec<_>>>()?;
    let near = near(scene, arguments)?;

    let mut found: Vec<(f32, Entity)> = Vec::new();
    for entity in scene.world.entities() {
        let has = |component: &&ComponentType| (component.has)(scene.world, entity);
        if !with.iter().all(has) || without.iter().any(has) {
            continue;
        }
        let mut distance = 0.0;
        if let Some((center, radius)) = near {
            let Some(bounds) = scene.setup.bounds_of(scene.world, entity) else {
                continue;
            };
            distance = bounds.center.distance(center);
            if distance.is_nan() || distance > radius {
                continue;
            }
        }
        let mut accepted = true;
        for condition in &conditions {
            accepted = accepted && condition.holds_for(scene, entity)?;
        }
        if accepted {
            found.push((distance, entity));
        }
    }
    found.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.index().cmp(&b.1.index())));

    let limit = arguments.count("limit")?.unwrap_or(DEFAULT_ROWS) as usize;
    let offset = arguments.count("offset")?.unwrap_or(0) as usize;
    let mut answer = Map::new();
    answer.insert("total".into(), found.len().into());
    let mut listing = Listing::new(limit, arguments.count("bytes")?);
    for &(distance, entity) in found.iter().skip(offset) {
        if listing.is_full() {
            listing.skip();
            continue;
        }
        let mut row = Map::new();
        row.insert("id".into(), format!("{entity:?}").into());
        if near.is_some() {
            row.insert("distance".into(), rounded(distance));
        }
        for (path, component, steps) in &shown {
            if let Some(value) = scene.component_value(entity, component, &steps[1..])? {
                row.insert((*path).into(), value);
            }
        }
        if shown.is_empty() {
            row.insert("has".into(), names_of(scene, entity).into());
        }
        listing.push(row.into());
    }
    listing.finish("rows", &mut answer);
    Ok(answer.into())
}
