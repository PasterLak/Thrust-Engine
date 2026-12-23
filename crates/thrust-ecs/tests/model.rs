#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::Arc;
use thrust_core::Random;
use thrust_ecs::{Changed, Component, Entity, Storage, With, Without, World, WorldLimits};

const STEPS: usize = if cfg!(miri) { 400 } else { 60_000 };

#[derive(Debug, PartialEq, Clone, Copy)]
struct Number(u32);
impl Component for Number {}

#[derive(Debug, Clone)]
struct Shared(Arc<u32>);
impl Component for Shared {}

#[derive(Debug, Clone)]
struct Rare(Arc<u32>);
impl Component for Rare {
    const STORAGE: Storage = Storage::Sparse;
}

struct Marker;
impl Component for Marker {}

#[repr(align(64))]
struct Wide([u8; 1500]);
impl Component for Wide {
    const TRACK_EACH: bool = true;
}

#[derive(Default, PartialEq, Debug)]
struct Expected {
    number: Option<u32>,
    shared: Option<u32>,
    rare: Option<u32>,
    marker: bool,
    wide: Option<u8>,
}

fn check(world: &mut World, model: &BTreeMap<Entity, Expected>) {
    assert_eq!(world.len(), model.len());
    for (&entity, expected) in model {
        let found = Expected {
            number: world.get::<Number>(entity).map(|value| value.0),
            shared: world.get::<Shared>(entity).map(|value| *value.0),
            rare: world.get::<Rare>(entity).map(|value| *value.0),
            marker: world.get::<Marker>(entity).is_some(),
            wide: world.get::<Wide>(entity).map(|value| value.0[1499]),
        };
        assert_eq!(&found, expected);
    }
    let mut query = world
        .query::<(Entity, &Shared, Option<&Number>), Without<Marker>>()
        .unwrap();
    let mut found: Vec<_> = query
        .on(world)
        .unwrap()
        .iter()
        .map(|(entity, shared, number)| (entity, *shared.0, number.map(|number| number.0)))
        .collect();
    found.sort_unstable();
    let wanted: Vec<_> = model
        .iter()
        .filter(|(_, expected)| !expected.marker)
        .filter_map(|(&entity, expected)| Some((entity, expected.shared?, expected.number)))
        .collect();
    assert_eq!(found, wanted);
    let mut query = world.query::<(Entity, &Rare), With<Number>>().unwrap();
    let mut found = Vec::new();
    query
        .on(world)
        .unwrap()
        .each(|(entity, rare)| found.push((entity, *rare.0)));
    found.sort_unstable();
    let wanted: Vec<_> = model
        .iter()
        .filter(|(_, expected)| expected.number.is_some())
        .filter_map(|(&entity, expected)| Some((entity, expected.rare?)))
        .collect();
    assert_eq!(found, wanted);
}

#[test]
fn random_operations_match_a_simple_model() {
    let mut random = Random::new(77);
    let mut world = World::default();
    let mut model: BTreeMap<Entity, Expected> = BTreeMap::new();
    let counter = Arc::new(5);
    for step in 0..STEPS {
        let value = step as u32;
        let picked = if model.is_empty() {
            None
        } else {
            model.keys().nth(random.index(model.len().min(300))).copied()
        };
        match (random.index(12), picked) {
            (0 | 1, _) => {
                let entity = world.spawn((Number(value), Shared(counter.clone()))).unwrap();
                let expected = Expected {
                    number: Some(value),
                    shared: Some(5),
                    ..Expected::default()
                };
                assert!(model.insert(entity, expected).is_none());
            }
            (2, _) => {
                let bundle = (Wide([step as u8; 1500]), Rare(counter.clone()));
                let entity = world.spawn(bundle).unwrap();
                let expected = Expected {
                    rare: Some(5),
                    wide: Some(step as u8),
                    ..Expected::default()
                };
                model.insert(entity, expected);
            }
            (3 | 4, Some(entity)) => {
                assert!(world.despawn(entity));
                assert!(!world.despawn(entity));
                model.remove(&entity);
            }
            (5, Some(entity)) => {
                world.insert(entity, (Shared(Arc::new(value)), Marker)).unwrap();
                let expected = model.get_mut(&entity).unwrap();
                (expected.shared, expected.marker) = (Some(value), true);
            }
            (6, Some(entity)) => {
                world.insert(entity, Rare(Arc::new(value))).unwrap();
                model.get_mut(&entity).unwrap().rare = Some(value);
            }
            (7, Some(entity)) => {
                world.remove::<(Rare, Marker)>(entity).unwrap();
                let expected = model.get_mut(&entity).unwrap();
                (expected.rare, expected.marker) = (None, false);
            }
            (8, Some(entity)) => {
                world.remove::<(Number, Shared)>(entity).unwrap();
                let expected = model.get_mut(&entity).unwrap();
                (expected.number, expected.shared) = (None, None);
            }
            (9, Some(entity)) => {
                if let Some(mut number) = world.get_mut::<Number>(entity) {
                    number.0 += 1;
                    *model.get_mut(&entity).unwrap().number.as_mut().unwrap() += 1;
                }
            }
            (10, Some(entity)) => {
                world.insert(entity, Wide([step as u8; 1500])).unwrap();
                model.get_mut(&entity).unwrap().wide = Some(step as u8);
            }
            _ => {}
        }
        if step % (STEPS / 20) == 0 {
            check(&mut world, &model);
        }
    }
    check(&mut world, &model);
    drop(world);
    assert_eq!(Arc::strong_count(&counter), 1);
}

#[test]
fn handles_are_not_reused() {
    let mut world = World::default();
    let first = world.spawn(Number(1)).unwrap();
    world.despawn(first);
    let second = world.spawn(Number(2)).unwrap();
    assert_eq!(first.index(), second.index());
    assert_ne!(first, second);
    assert!(world.get::<Number>(first).is_none());
    assert!(world.insert(first, Marker).is_err());
    assert_eq!(Entity::from_bits(second.to_bits()), Some(second));
}

#[test]
fn limits_and_bad_bundles_are_errors() {
    struct Huge(#[allow(dead_code)] [u8; 20_000]);
    impl Component for Huge {}
    let mut world = World::new(WorldLimits {
        entities: 3,
        ..WorldLimits::default()
    });
    let code = |result: thrust_core::Result<Entity>| result.unwrap_err().code;
    assert_eq!(code(world.spawn(Huge([0; 20_000]))), "ecs.row_too_large");
    assert_eq!(
        code(world.spawn((Number(1), Number(2)))),
        "ecs.duplicate_component"
    );
    world.spawn_batch((0..3).map(Number)).unwrap();
    assert_eq!(code(world.spawn(Number(9))), "ecs.entity_limit");
    let mut world = World::new(WorldLimits {
        chunks: 1,
        ..WorldLimits::default()
    });
    assert_eq!(
        world.spawn_batch((0..9000).map(Number)).unwrap_err().code,
        "ecs.chunk_limit"
    );
    assert!(world.query::<(&mut Number, &Number), ()>().is_err());
    let mut query = world.query::<&Number, ()>().unwrap();
    assert!(query.on(&mut World::default()).is_err());
}

#[test]
fn changes_are_seen_once_by_block_or_by_row() {
    let mut world = World::default();
    let numbers: Vec<_> = (0..10).map(|index| world.spawn(Number(index)).unwrap()).collect();
    let wides: Vec<_> = (0..4)
        .map(|index| world.spawn(Wide([index; 1500])).unwrap())
        .collect();
    let mut number_query = world.query::<Entity, Changed<Number>>().unwrap();
    let mut wide_query = world.query::<Entity, Changed<Wide>>().unwrap();
    let mut count = |world: &mut World| {
        (
            number_query.on(world).unwrap().iter().count(),
            wide_query.on(world).unwrap().iter().count(),
        )
    };
    assert_eq!(count(&mut world), (10, 4));
    assert_eq!(count(&mut world), (0, 0));
    world.get_mut::<Number>(numbers[3]).unwrap().0 = 5;
    world.get_mut::<Wide>(wides[1]).unwrap().0[0] = 5;
    assert_eq!(count(&mut world), (10, 1));
    world.insert(wides[2], Marker).unwrap();
    assert_eq!(count(&mut world), (0, 0));
}

#[test]
fn families_follow_their_parent() {
    let mut world = World::default();
    let [root, a, b, c, leaf] = [0, 1, 2, 3, 4].map(|index| world.spawn(Number(index)).unwrap());
    for child in [a, b, c] {
        world.set_parent(child, Some(root)).unwrap();
    }
    world.set_parent(leaf, Some(b)).unwrap();
    assert!(world.children(root).eq([a, b, c]));
    assert!(world.set_parent(root, Some(leaf)).is_err());
    world.set_parent(a, Some(c)).unwrap();
    assert!(world.children(root).eq([b, c]));
    assert_eq!(world.parent(a), Some(c));
    assert!(world.despawn(b));
    assert!(!world.contains(leaf));
    assert!(world.children(root).eq([c]));
    world.set_parent(c, None).unwrap();
    world.despawn(root);
    assert_eq!(world.len(), 2);
}
