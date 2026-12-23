# 005 ECS and jobs

## Goal
Iterate millions of components at memory speed, run systems in parallel safely, and keep results reproducible.

## World
- Archetype storage in fixed-size chunks, one aligned column per component.
- Entities are 64-bit: index and generation.
- Sparse storage is opt-in for components that are added and removed often.
- Change detection per chunk by default, per entity on request.
- Structural changes go through command buffers applied at sync points in a fixed order.
- Relations: parent and child first. General relations only if a real use appears.

## Systems
Systems are plain functions. Their parameters declare access.
```rust
fn integrate(time: Res<Time>, mut bodies: Query<(&mut Position, &Velocity)>) {
    bodies.par_each(|(position, velocity)| position.0 += velocity.0 * time.delta);
}
```
The schedule is built once from access sets and explicit ordering. Two systems that conflict without a declared order are an error at build time, not a silent choice. The valid schedules are those whose result is the same under any thread timing (`research.md`, Core ECS).

## Jobs
- One worker per physical core by default, work stealing, no other thread pools in the engine.
- Scoped parallel loops with grain size, and jobs with dependencies.
- A waiting worker runs other jobs.
- Blocking file access uses separate I/O threads.

## Determinism
- Fixed-step simulation with seeded random streams per system.
- Iteration order does not depend on thread timing.
- Parallel reductions combine in a fixed order.
- Two levels. `local`: same binary, same machine type, always on. `portable`: same result on every supported platform, required for lockstep and rollback.
- In `portable`, simulation uses engine math functions, no fused multiply-add and no fast-math. Its cost is measured, and rendering code is not affected.

## Reflection
Components derive type data used for snapshots, agent queries and hot reload checks. It has no cost when unused.

## Build or adopt
Decided: a custom ECS, because snapshots, determinism and agent queries depend on storage details. M2 ends with a comparison to `bevy_ecs`. If the custom version is more than 10% slower on the core benchmarks, adopt `bevy_ecs` behind our own API.

## Acceptance
- In `portable`, a recording gives the same hash on Windows and Linux.
- Storage passes Miri and randomized model tests.
- The same scenario with 1 and N workers produces the same state hash.
