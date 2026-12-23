#![allow(unsafe_code, clippy::unwrap_used)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use thrust_ecs::{Commands, Component, Entity, Query, ScheduleBuilder, Storage, World};
use thrust_jobs::{Jobs, JobsConfig};

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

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
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..300 {
        schedule.run(&mut world, &jobs).unwrap();
    }
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed) - before, 0);
}
