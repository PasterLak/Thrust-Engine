# 003 Render graph

## Goal
Passes declare what they read and write. The graph decides order, barriers and memory reuse.

## Declaration
`thrust-graph` holds `Graph<W>`. `W` is the project's own plain work type, so building a frame allocates nothing and the compiler is tested without a GPU.

```rust
graph.begin();
graph.pass("gbuffer", Work::Dispatch(gbuffer)).reads(Usage::Compute, &[sky]).writes(Usage::Compute, &[albedo]);
graph.prepare(gpu)?;
let mut commands = gpu.begin_frame()?;
graph.execute(&mut commands, |commands, name, work| record(commands, name, work))?;
```

- A resource is an image, a buffer, or one of three groups the GPU layer owns: `Vertices` of deforming meshes, `Shapes` (bottom-level structures) and `Scene` (top-level structure).
- A usage is `Compute`, `Shade`, `Target`, `Build`, `Transfer` or `Indirect`. It selects stages and access.
- Every resource a shader reaches must be declared, also through the bindless table or an address. Validation cannot see a missing declaration. The texture feedback buffer is the only exception: it takes atomic minima from any pass and is copied after the graph.
- A pass that reads a transient image before anything wrote it is an error.

## Compilation
1. Remove passes that only write transient images nobody reads.
2. Put every pass into the earliest level its inputs allow. Passes of one level overlap on the GPU, and one barrier separates two levels.
3. Compute the levels in which each transient image lives.
4. Merge the stages of a level into one synchronization2 memory barrier. The first use of a transient image discards its old content.

A plan is kept together with the structure it was compiled from, and an equal structure reuses it. Resources are numbered by first use, so swapping history images does not change the structure. The eight last used plans are kept.

## Transient memory
`Graph::create` makes an image whose content lives for one frame. All of them share one heap, and two images may overlap when their levels never do. Conflicts of all plans add up, so a pass that comes and goes settles after its first frames. A new placement waits for the GPU, which happens only after a change of size, settings or passes. An image that no plan used has no memory.

## History
Images that live longer than a frame belong to the caller, which swaps two of them by frame index.

## Introspection
`Graph::describe` writes JSON: levels, passes, usages in every barrier, and the place of every transient image.

## Not built yet
Recording on several threads, plugin stages. They need no change of declarations. Asynchronous compute was measured and left out (D110).

## Acceptance
- A unit-tested compiler that needs no GPU.
- Barriers between passes come only from the graph. The GPU layer adds its own around uploads, mip chains and presentation. Vendor passes (DLSS, neural) write their output with compute and transfer commands, so they declare both.
- A cached 50-pass graph meets the CPU budget in spec 009: 0.7 us median, 42 us when a plan is built (`cargo run --release -p thrust-graph --example measure`).
