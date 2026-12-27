#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use thrust_core::{Error, Result};
use thrust_ecs::{
    Changed, Codecs, Commands, Component, Entity, Layout, Query, RandomStream, Resource, Schedule,
    ScheduleBuilder, Storage, World,
};
use thrust_jobs::{Jobs, JobsConfig};

const COUNT: u32 = if cfg!(miri) { 40 } else { 5000 };
const PARTS: usize = 2;
const RUNS: usize = if cfg!(miri) { 4 } else { 40 };

#[derive(Debug)]
struct Number(u32);
impl Component for Number {}

struct Shared(Arc<u32>);
impl Component for Shared {
    const TRACK_EACH: bool = true;
}

struct Rare(Arc<u32>);
impl Component for Rare {
    const STORAGE: Storage = Storage::Sparse;
}

struct Private;
impl Component for Private {}

struct Total(u32);
impl Resource for Total {}

struct Device;
impl Resource for Device {}

fn put(value: u32, out: &mut Vec<u8>) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn take(input: &mut &[u8]) -> Result<u32> {
    let bytes = input
        .split_off(..4)
        .ok_or_else(|| Error::new("test.short", "short"))?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

fn codecs() -> Codecs {
    let mut codecs = Codecs::default();
    codecs.component::<Number>(|value, out| put(value.0, out), |input| take(input).map(Number));
    codecs.component::<Shared>(
        |value, out| put(*value.0, out),
        |input| Ok(Shared(Arc::new(take(input)?))),
    );
    codecs.component::<Rare>(
        |value, out| put(*value.0, out),
        |input| Ok(Rare(Arc::new(take(input)?))),
    );
    codecs.resource::<Total>(|value, out| put(value.0, out), |input| take(input).map(Total));
    codecs
}

fn churn(mut random: RandomStream, mut commands: Commands, numbers: Query<(Entity, &Number)>) {
    for (entity, number) in numbers.iter() {
        match random.index(40) {
            0 => commands.despawn(entity),
            1 => {
                let child = commands.spawn((Number(number.0 + 1), Shared(Arc::new(number.0))));
                commands.set_parent(child, Some(entity.into()));
            }
            2 => commands.insert(entity, Rare(Arc::new(number.0))),
            3 => commands.remove::<Shared>(entity),
            4 => commands.insert(entity, Number(random.index(1000) as u32)),
            _ => {}
        }
    }
}

fn start() -> (World, Schedule, Jobs) {
    let mut world = World::default();
    world.insert_resource(Total(4));
    world.insert_resource(Device);
    world.spawn_batch((0..COUNT).map(Number)).unwrap();
    let mut builder = ScheduleBuilder::new();
    builder.add(churn);
    let schedule = builder.build(&mut world).unwrap();
    let jobs = Jobs::new(JobsConfig {
        workers: 2,
        guests: 1,
    })
    .unwrap();
    (world, schedule, jobs)
}

#[test]
fn a_restored_world_continues_like_the_original() {
    let codecs = codecs();
    let (mut world, mut schedule, jobs) = start();
    let mut run = |world: &mut World| (0..RUNS).for_each(|_| schedule.run(world, &jobs).unwrap());
    run(&mut world);
    let saved = world.save(&codecs).unwrap();
    let hash = world.state_hash(&codecs).unwrap();
    let order: Vec<_> = world.entities().collect();
    run(&mut world);
    let later = world.state_hash(&codecs).unwrap();
    assert_ne!(hash, later);

    world.insert_resource(Total(9));
    world.load(&codecs, &saved).unwrap();
    assert!(world.entities().eq(order.iter().copied()));
    assert_eq!(world.state_hash(&codecs).unwrap(), hash);
    assert_eq!(world.save(&codecs).unwrap().len(), saved.len());
    assert_eq!(world.resource::<Total>().unwrap().0, 4);
    assert_eq!(world.unsaved_resources(&codecs).len(), 1);
    run(&mut world);
    assert_eq!(world.state_hash(&codecs).unwrap(), later);

    let (mut other, mut schedule, jobs) = start();
    other.load(&codecs, &saved).unwrap();
    assert_eq!(other.state_hash(&codecs).unwrap(), hash);
    (0..RUNS).for_each(|_| schedule.run(&mut other, &jobs).unwrap());
    assert_eq!(other.state_hash(&codecs).unwrap(), later);
}

fn small_family() -> (World, Vec<u8>, [Entity; 3]) {
    let mut world = World::default();
    let parent = world
        .spawn((Number(1), Shared(Arc::new(2)), Rare(Arc::new(3))))
        .unwrap();
    let child = world.spawn(Number(5)).unwrap();
    world.set_parent(child, Some(parent)).unwrap();
    let dead = world.spawn(Number(6)).unwrap();
    world.despawn(dead);
    let saved = world.save(&codecs()).unwrap();
    (world, saved, [parent, child, dead])
}

fn cut_snapshots(part: usize) {
    let (codecs, (mut world, saved, [parent, child, dead])) = (codecs(), small_family());
    for length in (part..saved.len()).step_by(PARTS) {
        assert!(world.load(&codecs, &saved[..length]).is_err());
        assert!(length < 4 || world.is_empty());
        world.spawn((Number(1), Shared(Arc::new(2)))).unwrap();
    }
    world.load(&codecs, &saved).unwrap();
    assert!(world.children(parent).eq([child]));
    assert!(!world.contains(dead));
}

fn altered_snapshots(part: usize) {
    let (codecs, (mut world, saved, _)) = (codecs(), small_family());
    for position in (4 + part..saved.len()).step_by(PARTS) {
        let mut damaged = saved.clone();
        damaged[position] ^= 0x5a;
        if world.load(&codecs, &damaged).is_ok() {
            world.spawn((Number(7), Shared(Arc::new(8)))).unwrap();
        } else {
            assert!(world.is_empty());
        }
    }
}

#[test]
fn cut_snapshots_are_errors_part_0() {
    cut_snapshots(0);
}

#[test]
fn cut_snapshots_are_errors_part_1() {
    cut_snapshots(1);
}

#[test]
fn altered_snapshots_are_safe_part_0() {
    altered_snapshots(0);
}

#[test]
fn altered_snapshots_are_safe_part_1() {
    altered_snapshots(1);
}

#[test]
fn unregistered_components_are_named() {
    let mut world = World::default();
    let entity = world.spawn((Number(1), Private)).unwrap();
    let error = world.save(&codecs()).unwrap_err();
    assert_eq!(error.code, "ecs.unsaved_component");
    assert!(error.message.contains("Private"));
    world.despawn(entity);
    assert!(world.save(&codecs()).is_ok());
}

#[test]
fn loading_counts_as_a_change() {
    let codecs = codecs();
    let mut world = World::default();
    world.spawn(Number(1)).unwrap();
    world.spawn(Shared(Arc::new(1))).unwrap();
    let mut numbers = world.query::<Entity, Changed<Number>>().unwrap();
    let mut shared = world.query::<Entity, Changed<Shared>>().unwrap();
    let mut count = |world: &mut World| {
        numbers.on(world).unwrap().iter().count() + shared.on(world).unwrap().iter().count()
    };
    assert_eq!((count(&mut world), count(&mut world)), (2, 0));
    let saved = world.save(&codecs).unwrap();
    world.load(&codecs, &saved).unwrap();
    assert_eq!((count(&mut world), count(&mut world)), (2, 0));
}

#[test]
fn entities_survive_as_text() {
    let mut world = World::default();
    let first = world.spawn(Number(1)).unwrap();
    world.despawn(first);
    let second = world.spawn(Number(1)).unwrap();
    assert_eq!(format!("{second:?}").parse::<Entity>().unwrap(), second);
    assert!("7".parse::<Entity>().is_err());
    assert!("1v4294967295".parse::<Entity>().is_err());
}

#[test]
fn a_changed_layout_is_refused_without_a_way_to_read_it() {
    let versioned = |text: &str| {
        let mut codecs = Codecs::default();
        let layout = Layout {
            text: text.into(),
            ..Layout::default()
        };
        codecs.component_with::<Number>(
            layout,
            |value, out| put(value.0, out),
            |input| take(input).map(Number),
        );
        codecs
    };
    let mut world = World::default();
    world.spawn(Number(3)).unwrap();
    let saved = world.save(&versioned("one")).unwrap();
    assert!(world.load(&versioned("one"), &saved).is_ok());
    let error = world.load(&versioned("two"), &saved).unwrap_err();
    assert_eq!(error.code, "ecs.changed_type");
    assert!(error.message.contains("Number") && world.is_empty());
}
