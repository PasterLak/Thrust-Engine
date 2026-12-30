#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use thrust_core::{Error, Fnv, Result};
use thrust_ecs::{
    Changed, Commands, Component, Entity, Local, Mut, Query, RandomStream, Res, ResMut, Resource,
    ScheduleBuilder, Storage, With, Without, World,
};
use thrust_jobs::{Jobs, JobsConfig};

const ENTITIES: usize = if cfg!(miri) { 60 } else { 20_000 };
const RUNS: usize = if cfg!(miri) { 4 } else { 60 };

struct Position(f32);
impl Component for Position {}

struct Velocity(f32);
impl Component for Velocity {}

struct Age(u32);
impl Component for Age {}

struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

struct Step(f32);
impl Resource for Step {}

#[derive(Default)]
struct Total(f32);
impl Resource for Total {}

fn pool(workers: usize) -> Jobs {
    Jobs::new(JobsConfig { workers, guests: 1 }).unwrap()
}

fn integrate(step: Res<Step>, mut bodies: Query<(&mut Position, &Velocity)>) {
    bodies.par_each_grain(16, |(position, velocity)| position.0 += velocity.0 * step.0);
}

fn grow_old(mut ages: Query<&mut Age>) {
    ages.par_each_slice(|ages| ages.iter_mut().for_each(|age| age.0 += 1));
}

fn ignite(mut random: RandomStream, mut commands: Commands, cold: Query<Entity, Without<Burning>>) {
    for entity in cold.iter() {
        if random.unit() < 0.02 {
            commands.insert(entity, Burning(3));
        }
    }
}

fn burn(mut commands: Commands, mut fires: Query<(Entity, &mut Burning, &Position)>) {
    fires.each(|(entity, burning, position)| {
        burning.0 -= 1;
        if burning.0 == 0 {
            commands.despawn(entity);
            commands.spawn((Position(position.0), Velocity(1.0), Age(0)));
        }
    });
}

fn sum(mut total: ResMut<Total>, positions: Query<&Position>) {
    total.0 = positions.iter().map(|position| position.0).sum();
}

fn simulate(workers: usize) -> (u64, usize) {
    let jobs = pool(workers);
    let mut world = World::default();
    world.insert_resource(Step(0.25));
    world.insert_resource(Total::default());
    world
        .spawn_batch((0..ENTITIES).map(|index| (Position(index as f32), Velocity(0.1), Age(0))))
        .unwrap();
    let mut builder = ScheduleBuilder::new();
    let moving = builder.add(integrate);
    builder.add(grow_old);
    let lighting = builder.add(ignite);
    let burning = builder.add(burn);
    let adding = builder.add(sum);
    builder
        .chain(&[moving, burning])
        .chain(&[lighting, burning, adding]);
    builder.order(moving, adding);
    let mut schedule = builder.build(&mut world).unwrap();
    for _ in 0..RUNS {
        schedule.run(&mut world, &jobs).unwrap();
    }
    let mut query = world
        .query::<(Entity, &Position, &Age, Option<&Burning>), ()>()
        .unwrap();
    let mut hash = Fnv::default().write(&world.resource::<Total>().unwrap().0.to_le_bytes());
    for (entity, position, age, burning) in query.on(&mut world).unwrap().iter() {
        hash = hash
            .write(&entity.to_bits().to_le_bytes())
            .write(&position.0.to_le_bytes())
            .write(&age.0.to_le_bytes())
            .write(&burning.map_or(0, |burning| burning.0).to_le_bytes());
    }
    (hash.finish(), world.len())
}

#[test]
fn one_and_many_workers_give_the_same_state() {
    let expected = simulate(1);
    assert_eq!(expected.1, ENTITIES);
    for workers in if cfg!(miri) { vec![3] } else { vec![2, 5, 12] } {
        assert_eq!(simulate(workers), expected);
    }
}

fn build_error(add: impl FnOnce(&mut ScheduleBuilder)) -> Error {
    let mut builder = ScheduleBuilder::new();
    add(&mut builder);
    builder.build(&mut World::default()).err().unwrap()
}

#[test]
fn conflicts_need_an_order() {
    let error = build_error(|builder| {
        builder.add(integrate);
        builder.add(sum);
    });
    assert_eq!(error.code, "ecs.unordered_conflict");
    assert!(error.message.contains("integrate") && error.message.contains("Position"));
    let error = build_error(|builder| {
        builder.add(grow_old);
        builder.add(|_: &mut World| {});
    });
    assert_eq!(error.code, "ecs.unordered_conflict");
    let error = build_error(|builder| {
        builder.add(|_: Query<&mut Age>, _: Query<&Age>| {});
    });
    assert_eq!(error.code, "ecs.system_alias");
    let error = build_error(|builder| {
        let (a, b) = (builder.add(|| {}), builder.add(|| {}));
        builder.order(a, b).order(b, a);
    });
    assert_eq!(error.code, "jobs.cycle");
}

#[test]
fn disjoint_queries_do_not_conflict() {
    let mut builder = ScheduleBuilder::new();
    builder.add(|_: Query<&mut Age, With<Velocity>>, _: Query<&mut Age, Without<Velocity>>| {});
    assert!(builder.build(&mut World::default()).is_ok());
}

#[test]
fn commands_reach_ordered_systems_and_new_entities_can_be_linked() {
    let mut world = World::default();
    let mut builder = ScheduleBuilder::new();
    let spawn = builder.add(|mut commands: Commands, mut done: Local<bool>| {
        if !std::mem::replace(&mut *done, true) {
            let parent = commands.spawn(Age(1));
            let child = commands.spawn(());
            commands.insert(child, Age(2));
            commands.set_parent(child, Some(parent.into()));
        }
    });
    let check = builder.add(|world: &mut World| {
        let mut ages = world.query::<(Entity, &Age), ()>().unwrap();
        let found: Vec<_> = ages
            .on(world)
            .unwrap()
            .iter()
            .map(|(entity, age)| (entity, age.0))
            .collect();
        assert_eq!(found.iter().map(|(_, age)| age).sum::<u32>(), 3);
        let parent = found.iter().find(|(_, age)| *age == 1).unwrap().0;
        assert_eq!(world.children(parent).count(), 1);
    });
    builder.order(spawn, check);
    let mut schedule = builder.build(&mut world).unwrap();
    let jobs = pool(3);
    schedule.run(&mut world, &jobs).unwrap();
    schedule.run(&mut world, &jobs).unwrap();
}

#[test]
fn unused_commands_release_their_values() {
    struct Held(#[allow(dead_code)] Arc<()>);
    impl Component for Held {}
    let value = Arc::new(());
    let held = value.clone();
    let mut world = World::default();
    let mut builder = ScheduleBuilder::new();
    let spawn = builder.add(move |mut commands: Commands| {
        commands.spawn(Held(held.clone()));
    });
    let fail = builder.add(|_: Res<Step>| {});
    builder.order(spawn, fail);
    let mut schedule = builder.build(&mut world).unwrap();
    let error = schedule.run(&mut world, &pool(2)).unwrap_err();
    assert_eq!(error.code, "ecs.missing_resource");
    assert_eq!(Arc::strong_count(&value), 3);
    drop((schedule, world));
    assert_eq!(Arc::strong_count(&value), 1);
}

#[test]
fn systems_see_changes_since_their_last_run() {
    #[derive(Default)]
    struct Seen(Vec<usize>);
    impl Resource for Seen {}
    let mut world = World::default();
    world.insert_resource(Seen::default());
    world.spawn_batch((0..5).map(Age)).unwrap();
    let mut builder = ScheduleBuilder::new();
    let watch = builder.add(|mut seen: ResMut<Seen>, ages: Query<&Age, Changed<Age>>| {
        seen.0.push(ages.iter().count());
    });
    let touch = builder.add(|mut runs: Local<u32>, mut ages: Query<Mut<Age>>| -> Result<()> {
        *runs += 1;
        if *runs == 2 {
            ages.each(|mut age| age.0 += 1);
        }
        Ok(())
    });
    builder.order(watch, touch);
    let mut schedule = builder.build(&mut world).unwrap();
    let jobs = pool(1);
    for _ in 0..4 {
        schedule.run(&mut world, &jobs).unwrap();
    }
    assert_eq!(world.resource::<Seen>().unwrap().0, [5, 0, 5, 0]);
}

#[test]
fn two_random_streams_of_one_system_differ() {
    let mut world = World::default();
    let mut builder = ScheduleBuilder::new();
    builder.add(|mut one: RandomStream, mut other: RandomStream| {
        assert_ne!([(); 4].map(|()| one.unit()), [(); 4].map(|()| other.unit()));
    });
    let mut schedule = builder.build(&mut world).unwrap();
    schedule.run(&mut world, &pool(1)).unwrap();
}

#[test]
fn a_system_that_could_not_start_sees_the_changes_later() {
    let mut world = World::default();
    world.spawn_batch((0..5).map(Age)).unwrap();
    let mut builder = ScheduleBuilder::new();
    builder.add(|ages: Query<&Age, Changed<Age>>, mut total: ResMut<Total>| {
        total.0 += ages.iter().count() as f32;
    });
    let mut schedule = builder.build(&mut world).unwrap();
    let jobs = pool(1);
    let error = schedule.run(&mut world, &jobs).unwrap_err();
    assert_eq!(error.code, "ecs.missing_resource");
    world.insert_resource(Total(0.0));
    for _ in 0..2 {
        schedule.run(&mut world, &jobs).unwrap();
    }
    assert_eq!(world.resource::<Total>().unwrap().0, 5.0);
}

#[test]
fn a_schedule_tells_the_time_of_each_system_only_when_asked() {
    let mut world = World::default();
    let mut builder = ScheduleBuilder::new();
    let pause = std::time::Duration::from_millis(20);
    builder.add(move || std::thread::sleep(pause));
    builder.add(|mut commands: Commands| {
        commands.spawn(Age(0));
    });
    let mut schedule = builder.build(&mut world).unwrap();
    let jobs = pool(1);
    schedule.run(&mut world, &jobs).unwrap();
    assert!(schedule.times().all(|(_, time)| time.is_zero()));
    schedule.measure(true);
    schedule.run(&mut world, &jobs).unwrap();
    let times: Vec<_> = schedule.times().collect();
    assert_eq!(times.len(), 2);
    assert_eq!(times.iter().filter(|(_, time)| *time >= pause).count(), 1);
    schedule.measure(false);
    assert!(schedule.times().all(|(_, time)| time.is_zero()));
}
