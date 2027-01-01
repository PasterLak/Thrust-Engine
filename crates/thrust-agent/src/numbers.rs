use crate::scene::Scene;
use serde_json::Value;
use thrust_core::Result;
use thrust_ecs::Entity;

fn broken_number(value: &Value, path: &mut String) -> bool {
    let inside = |path: &mut String, name: &str, value: &Value| {
        let length = path.len();
        path.push('.');
        path.push_str(name);
        let broken = broken_number(value, path);
        if !broken {
            path.truncate(length);
        }
        broken
    };
    match value {
        Value::String(text) => matches!(text.as_str(), "NaN" | "inf" | "-inf"),
        Value::Array(items) => {
            let mut items = items.iter().enumerate();
            items.any(|(index, item)| inside(path, &index.to_string(), item))
        }
        Value::Object(fields) => fields.iter().any(|(name, field)| inside(path, name, field)),
        _ => false,
    }
}

pub(crate) fn each_broken(
    scene: &Scene<'_>,
    mut found: impl FnMut(Option<Entity>, &str) -> Result<()>,
) -> Result<()> {
    let registry = &scene.setup.registry;
    let mut check = |owner: Option<Entity>, name: &str, value: Option<Value>| {
        let mut path = name.to_owned();
        if value.is_some_and(|value| broken_number(&value, &mut path)) {
            return found(owner, &path);
        }
        Ok(())
    };
    for resource in registry.resources() {
        check(None, resource.name, (resource.pick)(scene.world, &[]))?;
    }
    for entity in scene.world.entities() {
        for component in registry.components() {
            let value = (component.pick)(scene.world, entity, &[]);
            check(Some(entity), component.name, value)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn broken_numbers_are_named_by_their_path() {
        let mut path = String::from("Body");
        let value = json!({"name": "crate", "speed": [0.0, 1.0, "NaN"], "mass": 3});
        assert!(broken_number(&value, &mut path));
        assert_eq!(path, "Body.speed.2");
        let mut path = String::from("Body");
        assert!(!broken_number(&json!({"at": [1, 2], "name": "in"}), &mut path));
        assert_eq!(path, "Body");
    }
}
