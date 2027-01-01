# 005 ECS and jobs

## Goal
Iterate millions of components at memory speed, run systems in parallel safely, and keep results reproducible.

## World
- Archetype storage in 16 KB chunks, one column per component, aligned to 64 bytes. All chunks of an archetype but the last are full.
- Entities are 64-bit: index and generation. An index is retired when its generations run out.
- Sparse storage is opt-in with `Component::STORAGE`. It does not change the archetype. A query that needs a sparse component walks the smallest sparse set.
- Change detection per chunk by default, per entity with `Component::TRACK_EACH`. `&mut T` marks what it visits, `Mut<T>` marks only what is written.
- `WorldLimits` bounds entities and chunks. Reaching a limit is an error, not a panic. `World::memory` reports bytes and the chunk peak.
- Structural changes go through command buffers applied at sync points in a fixed order.
- Relations: parent and child first. General relations only if a real use appears. `Family` links siblings in place, children keep their insertion order, and despawning a parent despawns its descendants.

## Systems
Systems are plain functions. Their parameters declare access.
```rust
fn integrate(time: Res<Time>, mut bodies: Query<(&mut Position, &Velocity)>) {
    bodies.par_each(|(position, velocity)| position.0 += velocity.0 * time.delta);
}
```
Parameters: `Query`, `Res`, `ResMut`, `Commands`, `Local`, `RandomStream`, `&Jobs`. A system may return `Result<()>`. A system that takes `&mut World` runs alone.

`each`, `each_slice` and their `par_` forms are the fast paths. `par_each_grain` sets the number of rows per job when one row is expensive.

The schedule is built once from access sets and explicit ordering. Two systems that conflict without a declared order are an error at build time, not a silent choice. The valid schedules are those whose result is the same under any thread timing (`research.md`, Core ECS). Queries that `With` and `Without` make disjoint do not conflict.

`Schedule::measure(true)` notes how long each system and its commands took in the last run, and `times` lists it in schedule order. Off, which is the default, no clock is read. In a browser it stays off.

Commands are applied at a sync point placed before the first system ordered after them, and at the end of the run, in schedule order. `Commands::spawn` returns a `NewEntity`, valid only for commands of the same system run, because handing out real ids in parallel would depend on thread timing. Commands for a dead entity are skipped. If a system fails, the rest of the run finishes and the first error in schedule order is returned. A system that could not start, as without its resource, sees all changes since its last real run when it does.

## Jobs
- One worker per logical processor by default, `JobsConfig::workers` changes it. The calling thread is one of them. Work stealing. Rapier with the feature `cores`, streaming, baking and `thrust_core::parallel` have threads of their own. The last one serves loading and baking, not frames. Workers and the thread that makes `Jobs` register with the deque at the start, so the first steal in a later frame does not allocate. Other guests do it at their first steal.
- Up to `JobsConfig::guests` outside threads may run work at once. A further one runs its work alone.
- Scoped parallel loops with grain size, ordered reductions, and `JobGraph` for jobs with dependencies. Nothing allocates while they run.
- Each worker queues at most 64 jobs. When its queue is full, a job runs at once on the thread that made it.
- A waiting worker runs other jobs. Idle workers spin briefly, then sleep.
- A panic in a job reaches the caller after the other jobs end. In the long-lived `Workers` of `thrust-core` it is the answer of that job as an error, and the thread goes on. Release builds of the engine abort on a panic instead.
- Blocking file access uses separate I/O threads.

## Determinism
- Fixed-step simulation with seeded random streams per system. Each run starts a stream from `WorldLimits::seed`, the system name and the number of schedule runs of the world, so a restored world repeats the same numbers. Several streams of one system differ.
- Iteration order does not depend on thread timing.
- Parallel reductions combine in a fixed order.
- Two levels. `local`: same binary, same machine type, always on. `portable`: same result on every supported platform, required for lockstep and rollback between different systems. It is planned and not built: today such games need the same program on the same system.
- In `portable`, simulation uses engine math functions, no fused multiply-add and no fast-math. Its cost is measured, and rendering code is not affected.

## Reflection
Components get type data for snapshots, agent queries and hot reload checks with the macro `reflect!` in `thrust-reflect`. It has no cost when unused.

## Snapshots
`World::save` and `World::load` take `Codecs`, one encoder and decoder per type. They keep entity ids, the free list and row order, so a restored world continues exactly like the original. `World::state_hash` does not depend on storage order. A damaged snapshot, also one whose families form a loop, is an error and leaves the world empty.

A snapshot names every type once, together with the text of its layout. `Registry` takes that text from `Reflect::kind`. When a type has changed since, its old values are read by the old layout and fitted with `Reflect::adapt`, as in a hot reload: fields may be added, removed, reordered or change their number type, and a new field starts at zero. Types registered by hand have an empty layout unless `component_with` or `resource_with` gives one, and a mismatch is `ecs.changed_type`. A type that was renamed or no longer exists is `ecs.unknown_type`. After loading, everything counts as changed.

Archetypes made after the snapshot stay known. A system whose result depends on the order of archetypes can then differ from a run in a new process.

## Build or adopt
Decided: a custom ECS, because snapshots, determinism and agent queries depend on storage details. If the custom version is more than 10% slower than `bevy_ecs` on the core benchmarks, adopt `bevy_ecs` behind our own API.

First comparison, 2026-12-23, `bevy_ecs` 0.20.1, i7-12700K, 12 workers, microseconds. Medians, except the single spawn run. Timings moved by up to a factor of two between runs, so only large gaps mean something.

| Benchmark | Ours | `bevy_ecs` |
|---|---:|---:|
| Spawn 1 million, new world | 24 700 | 33 900 |
| Integrate 1 million, one thread | 1450 to 1550 | 1550 to 2180 |
| Integrate 1 million, parallel | 220 to 400 | 680 |
| Insert and remove a table component, 100 000 | 5900 | 7700 |
| Insert and remove a sparse component, 100 000 | 3700 | 4700 |
| Get by entity, 100 000 | 360 | 420 to 890 |
| Schedule of 100 empty systems | 17 | 48 |

`cargo run --release -p thrust-ecs --example measure 12` prints our side.

## Acceptance
- In `portable`, a recording gives the same hash on Windows and Linux.
- Storage passes Miri and randomized model tests.
- The same scenario with 1 and N workers produces the same state hash.
