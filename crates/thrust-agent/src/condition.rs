use crate::arguments::bad;
use crate::scene::Scene;
use serde_json::Value;
use thrust_core::Result;
use thrust_ecs::Entity;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Test {
    Equal,
    Different,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

const TESTS: [(&str, Test); 7] = [
    ("<=", Test::LessOrEqual),
    (">=", Test::GreaterOrEqual),
    ("!=", Test::Different),
    ("==", Test::Equal),
    ("=", Test::Equal),
    ("<", Test::Less),
    (">", Test::Greater),
];

#[derive(Debug)]
enum Operand {
    Count(Vec<String>),
    Distance(String, String),
    Path(String),
}

#[derive(Debug)]
pub(crate) struct Condition {
    pub text: String,
    left: Operand,
    test: Test,
    right: Value,
}

fn call<'a>(text: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let inside = text.strip_prefix(name)?.trim_start();
    let inside = inside.strip_prefix('(')?.strip_suffix(')')?;
    Some(inside.split(',').map(str::trim).collect())
}

fn compare(left: &Value, test: Test, right: &Value) -> bool {
    if let (Some(left), Some(right)) = (left.as_f64(), right.as_f64()) {
        return match test {
            Test::Equal => left == right,
            Test::Different => left != right,
            Test::Less => left < right,
            Test::LessOrEqual => left <= right,
            Test::Greater => left > right,
            Test::GreaterOrEqual => left >= right,
        };
    }
    match test {
        Test::Equal => left == right,
        Test::Different => left != right,
        _ => false,
    }
}

impl Condition {
    pub fn parse(text: &str) -> Result<Self> {
        let example = || {
            bad(format_args!(
                "{text:?} is not a condition, write Health.points < 20, count(Enemy) = 0 or distance(Player, Door) < 1.5"
            ))
        };
        let position = text.find(['<', '>', '=', '!']).ok_or_else(example)?;
        let (left, rest) = text.split_at(position);
        let (sign, test) = TESTS
            .into_iter()
            .find(|(sign, _)| rest.starts_with(sign))
            .ok_or_else(example)?;
        let (left, right) = (left.trim(), rest[sign.len()..].trim());
        if left.is_empty() || right.is_empty() {
            return Err(example());
        }
        let left = if let Some(names) = call(left, "count") {
            Operand::Count(names.into_iter().map(Into::into).collect())
        } else if let Some(names) = call(left, "distance") {
            match names.as_slice() {
                [from, to] => Operand::Distance((*from).into(), (*to).into()),
                _ => return Err(example()),
            }
        } else {
            Operand::Path(left.into())
        };
        Ok(Self {
            text: text.into(),
            left,
            test,
            right: serde_json::from_str(right).unwrap_or_else(|_| right.into()),
        })
    }

    pub fn parse_all(texts: &[&str]) -> Result<Vec<Self>> {
        texts.iter().map(|text| Self::parse(text)).collect()
    }

    pub fn holds(&self, scene: &Scene<'_>) -> Result<bool> {
        Ok(self.broken_by(scene)?.is_none())
    }

    pub fn broken_by(&self, scene: &Scene<'_>) -> Result<Option<Value>> {
        let left = match &self.left {
            Operand::Count(names) => {
                let components = names
                    .iter()
                    .map(|name| scene.setup.registry.find_component(name))
                    .collect::<Result<Vec<_>>>()?;
                let has_all = |entity: &Entity| {
                    components
                        .iter()
                        .all(|component| (component.has)(scene.world, *entity))
                };
                scene.world.entities().filter(has_all).count().into()
            }
            Operand::Distance(from, to) => f64::from(scene.center(from)?.distance(scene.center(to)?)).into(),
            Operand::Path(path) => {
                let steps: Vec<_> = path.split('.').collect();
                scene.value(steps[0], &steps[1..])?
            }
        };
        Ok((!compare(&left, self.test, &self.right)).then_some(left))
    }

    pub fn holds_for(&self, scene: &Scene<'_>, entity: Entity) -> Result<bool> {
        let Operand::Path(path) = &self.left else {
            return Err(bad("where compares components, like Health.points < 20"));
        };
        let steps: Vec<_> = path.split('.').collect();
        let component = scene.setup.registry.find_component(steps[0])?;
        let value = scene.component_value(entity, component, &steps[1..])?;
        Ok(value.is_some_and(|value| compare(&value, self.test, &self.right)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_are_read_and_bad_ones_are_explained() {
        let condition = Condition::parse("Health.points<= 20").unwrap();
        assert_eq!(condition.test, Test::LessOrEqual);
        assert_eq!(condition.right, 20);
        assert!(matches!(condition.left, Operand::Path(path) if path == "Health.points"));
        let condition = Condition::parse("distance(Player, 4v0) > 1.5").unwrap();
        assert!(matches!(condition.left, Operand::Distance(_, to) if to == "4v0"));
        let condition = Condition::parse("Brain.mood = Angry").unwrap();
        assert_eq!(condition.right, "Angry");
        for text in ["Health", "Health.points <", "< 4", "distance(A) < 3", "a ! 3"] {
            assert_eq!(Condition::parse(text).unwrap_err().code, "agent.arguments");
        }
    }

    #[test]
    fn values_that_are_not_numbers_are_never_ordered() {
        assert!(!compare(&"NaN".into(), Test::Less, &3.into()));
        assert!(!compare(&"NaN".into(), Test::Greater, &3.into()));
        assert!(compare(&"NaN".into(), Test::Equal, &"NaN".into()));
        assert!(compare(&3.0.into(), Test::Equal, &3.into()));
    }
}
