# 003 Render graph

## Goal
Passes declare what they read and write. The graph decides order, barriers, memory reuse and queues.

## Declaration
```rust
let depth = graph.image("depth", ImageDesc::depth(view.size));
graph
    .raster("gbuffer")
    .depth(depth)
    .color(albedo)
    .read(instances)
    .run(move |cmd| cmd.draw_indirect_count(&draws));
```
Passes capture plain data and handles. They cannot reach the world, so they record in parallel.

A graph is built for a list of views. One view is only the common case.

## Compilation
1. Remove passes whose outputs are never used.
2. Order passes to reduce barriers and to widen async compute overlap.
3. Compute lifetimes and alias transient memory.
4. Generate synchronization2 barriers and queue transfers.
5. Record on workers and submit in batches.

A plan is cached under a hash of the graph structure. An unchanged structure skips steps 1 to 4.

## History
Temporal resources are declared with a history length. The graph rotates them and reports a reset on resize or camera cut.

## Extension
Plugins add passes at named stages: `geometry`, `lighting`, `transparent`, `upscale`, `post`, `present`. A plugin can also replace a stage's producer by writing the same declared output.

## Introspection
The graph can be dumped as JSON: passes, resources, barriers, aliasing, timings. Any resource can be captured by name.

## Acceptance
- A unit-testable compiler that needs no GPU.
- No hand-written barrier outside the graph executor.
- A cached 50-pass graph meets the CPU budget in spec 009.
