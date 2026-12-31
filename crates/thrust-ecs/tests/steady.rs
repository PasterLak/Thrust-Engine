#![allow(clippy::unwrap_used)]

use thrust_counting::allocations;
use thrust_ecs::{Commands, Component, Entity, Query, ScheduleBuilder, Storage, World};
use thrust_jobs::{Jobs, JobsConfig};

struct Heat(f32);
impl Component for Heat {}

struct Flag;
impl Component for Flag {
    const STORAGE: Storage = Storage::Sparse;
}

#[test]
fn a_steady_frame_never_allocates() {
    let jobs = Jobs::new(JobsConfig {
        workers: 4,
        guests: 1,
    })
    .unwrap();
    let mut world = World::default();
    world
        .spawn_batch((0..50_000).map(|index| (Heat(index as f32),)))
        .unwrap();
    let mut builder = ScheduleBuilder::new();
    let warm = builder.add(|mut heats: Query<&mut Heat>| heats.par_each(|heat| heat.0 += 1.0));
    let replace = builder.add(|mut commands: Commands, heats: Query<(Entity, &Heat)>| {
        for (entity, heat) in heats.iter().step_by(700) {
            commands.despawn(entity);
            let fresh = commands.spawn((Heat(heat.0),));
            commands.insert(fresh, Flag);
        }
    });
    builder.order(warm, replace);
    for _ in 0..100 {
        builder.add(|| {});
    }
    let mut schedule = builder.build(&mut world).unwrap();
    for _ in 0..1000 {
        schedule.run(&mut world, &jobs).unwrap();
    }
    let before = allocations();
    for _ in 0..300 {
        schedule.run(&mut world, &jobs).unwrap();
    }
    assert_eq!(allocations() - before, 0);
}
