#![allow(clippy::unwrap_used)]

use thrust_counting::{bench, bench_fresh};
use thrust_ecs::{Component, Entity, ScheduleBuilder, World};
use thrust_jobs::{Jobs, JobsConfig};

struct Position([f32; 3]);
impl Component for Position {}

struct Velocity([f32; 3]);
impl Component for Velocity {}

struct Tag;
impl Component for Tag {}

fn moving(count: usize) -> World {
    let mut world = World::default();
    let bundles = (0..count).map(|_| (Position([0.0; 3]), Velocity([1.0; 3])));
    world.spawn_batch(bundles).unwrap();
    world
}

#[test]
#[ignore = "benchmark"]
fn bench_entities() {
    let mut world = moving(100_000);
    let mut bodies = world.query::<(&mut Position, &Velocity), ()>().unwrap();
    bench("ecs/integrate 100000 entities", || {
        bodies.on(&mut world).unwrap().each(|(position, velocity)| {
            for (place, speed) in position.0.iter_mut().zip(velocity.0) {
                *place += speed / 60.0;
            }
        });
    });
    let mut all = world.query::<Entity, ()>().unwrap();
    let entities: Vec<_> = all.on(&mut world).unwrap().iter().step_by(10).collect();
    bench("ecs/insert and remove a component 10000 times", || {
        for &entity in &entities {
            world.insert(entity, Tag).unwrap();
        }
        for &entity in &entities {
            world.remove::<Tag>(entity).unwrap();
        }
    });
    bench_fresh(
        "ecs/a new world of 100000 entities",
        || (),
        |()| drop(moving(100_000)),
    );
}

#[test]
#[ignore = "benchmark"]
fn bench_a_schedule() {
    let config = JobsConfig {
        workers: 4,
        guests: 1,
    };
    let jobs = Jobs::new(config).unwrap();
    let mut world = World::default();
    let mut builder = ScheduleBuilder::new();
    for _ in 0..100 {
        builder.add(|| {});
    }
    let mut schedule = builder.build(&mut world).unwrap();
    bench("ecs/a schedule of 100 empty systems", || {
        schedule.run(&mut world, &jobs).unwrap();
    });
}
