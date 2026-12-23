use std::hint::black_box;
use std::time::Instant;
use thrust_core::Result;
use thrust_core::math::Vec3;
use thrust_ecs::{Component, Entity, Query, Schedule, ScheduleBuilder, Storage, World};
use thrust_jobs::{Jobs, JobsConfig};

const ENTITIES: usize = 1_000_000;
const MOVED: usize = 100_000;
const CACHED: usize = 20_000;
const DELTA: f32 = 1.0 / 60.0;

#[derive(Clone, Copy)]
struct Position(Vec3);
impl Component for Position {}

#[derive(Clone, Copy)]
struct Velocity(Vec3);
impl Component for Velocity {}

struct Tag;
impl Component for Tag {}

struct Rare;
impl Component for Rare {
    const STORAGE: Storage = Storage::Sparse;
}

fn median(mut run: impl FnMut() -> Result<()>) -> Result<f64> {
    let mut times = Vec::new();
    for _ in 0..101 {
        let start = Instant::now();
        run()?;
        times.push(start.elapsed().as_secs_f64());
    }
    times.sort_unstable_by(f64::total_cmp);
    Ok(times[50])
}

fn report(name: &str, seconds: f64) {
    println!("{name:<44} {:>9.1} us", seconds * 1e6);
}

fn empty_schedule(world: &mut World) -> Result<Schedule> {
    let mut builder = ScheduleBuilder::new();
    for _ in 0..100 {
        builder.add(|| {});
    }
    builder.build(world)
}

fn main() -> Result<()> {
    let cores = std::env::args().nth(1).and_then(|count| count.parse().ok());
    let mut config = JobsConfig::default();
    config.workers = cores.unwrap_or(config.workers);
    let jobs = Jobs::new(config).map_err(|error| thrust_core::Error::new(error.code(), error))?;
    let bundle = (Position(Vec3::ZERO), Velocity(Vec3::ONE));

    let start = Instant::now();
    let mut world = World::default();
    world.spawn_batch((0..ENTITIES).map(|_| bundle))?;
    report("spawn 1M in a batch, new world", start.elapsed().as_secs_f64());
    let memory = world.memory();
    println!("memory {memory:?}");

    let mut bodies = world.query::<(&mut Position, &Velocity), ()>()?;
    let time = median(|| {
        bodies
            .on(&mut world)?
            .each(|(position, velocity)| position.0 += velocity.0 * DELTA);
        Ok(())
    })?;
    report("integrate 1M, one thread", time);
    let time = median(|| {
        bodies.on(&mut world)?.each_slice(|(positions, velocities)| {
            for (position, velocity) in positions.iter_mut().zip(velocities) {
                position.0 += velocity.0 * DELTA;
            }
        });
        Ok(())
    })?;
    report("integrate 1M, one thread, slices", time);
    let mut cached = World::default();
    cached.spawn_batch((0..CACHED).map(|_| bundle))?;
    let mut near = cached.query::<(&mut Position, &Velocity), ()>()?;
    let time = median(|| {
        for _ in 0..ENTITIES / CACHED {
            near.on(&mut cached)?
                .each(|(position, velocity)| position.0 += velocity.0 * DELTA);
        }
        Ok(())
    })?;
    report("integrate 20k in cache 50 times, one thread", time);
    let time = median(|| {
        bodies
            .on(&mut world)?
            .iter_mut()
            .for_each(|(position, velocity)| position.0 += velocity.0 * DELTA);
        Ok(())
    })?;
    report("integrate 1M, one thread, iterator", time);
    let time = median(|| {
        bodies
            .on_jobs(&mut world, &jobs)?
            .par_each(|(position, velocity)| position.0 += velocity.0 * DELTA);
        Ok(())
    })?;
    report(&format!("integrate 1M, {} workers", jobs.workers()), time);

    let mut all = world.query::<Entity, ()>()?;
    let entities: Vec<_> = all.on(&mut world)?.iter().step_by(ENTITIES / MOVED).collect();
    let time = median(|| {
        for &entity in &entities {
            world.insert(entity, Tag)?;
        }
        for &entity in &entities {
            world.remove::<Tag>(entity)?;
        }
        Ok(())
    })?;
    report("insert and remove a table component, 100k", time);
    let time = median(|| {
        for &entity in &entities {
            world.insert(entity, Rare)?;
        }
        for &entity in &entities {
            world.remove::<Rare>(entity)?;
        }
        Ok(())
    })?;
    report("insert and remove a sparse component, 100k", time);
    let time = median(|| {
        for &entity in &entities {
            black_box(world.get::<Position>(entity));
        }
        Ok(())
    })?;
    report("get by entity, 100k", time);

    let mut small = World::default();
    let mut schedule = empty_schedule(&mut small)?;
    report("100 empty systems", median(|| schedule.run(&mut small, &jobs))?);
    let single = Jobs::new(JobsConfig {
        workers: 1,
        guests: 1,
    })
    .map_err(|error| thrust_core::Error::new(error.code(), error))?;
    report(
        "100 empty systems, one worker",
        median(|| schedule.run(&mut small, &single))?,
    );

    let mut builder = ScheduleBuilder::new();
    builder.add(|mut bodies: Query<(&mut Position, &Velocity)>| {
        bodies.par_each(|(position, velocity)| position.0 += velocity.0 * DELTA);
    });
    let mut schedule = builder.build(&mut world)?;
    report(
        "integrate 1M as a parallel system",
        median(|| schedule.run(&mut world, &jobs))?,
    );
    Ok(())
}
