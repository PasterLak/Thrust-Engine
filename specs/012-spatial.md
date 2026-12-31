# 012 Spatial structures

## Goal
Fast spatial queries for gameplay, physics, networking and culling. Crate `thrust-spatial`, layer L1, depends on `thrust-core` only and runs headless.

## Design
Items are `u32` indices chosen by the caller. Payloads stay in the caller's arrays. Queries call a visitor and return nothing, so they do not allocate; traversal uses a 64-entry inline stack and allocates only if a tree is deeper than that.

| Structure | Use it for | Cost to change |
|---|---|---|
| `SpatialHash` | Many points of similar spacing that all move: particles, crowds, boids | Full rebuild each frame |
| `Bvh` | Static geometry, or a fixed set that deforms. Fastest box and ray queries | `build` for new sets, `refit` for motion |
| `DynamicTree` | Moving boxes of any size, physics broad phase, rays | `update`, free while inside the margin |
| `Octree` | Moving boxes with cheap edits and few queries, unbounded world growth | `update`, constant time inside a cell |
| `Quadtree` | The same on a plane: 2D games, maps, units on a landscape, wherever height does not separate items | `update`, constant time inside a cell |
| `KdTree` | Nearest and k nearest of fixed points | Rebuild |
| `SweepAndPrune` | All overlapping pairs | Sort each call |

- `DynamicTree` queries return candidates, because stored boxes are enlarged by the margin. The other structures return exact results.
- `ProxyId` and `LooseId` carry a generation, so an id of a removed item is rejected.
- `Octree` and `Quadtree` are one `LooseTree<Space>` over boxes (`Aabb`) and rectangles (`Rect`). It is loose (cells accept boxes up to twice their size), grows at the root and reuses empty nodes. Choose a minimum cell size near the size of a typical item.
- `Ray` accepts zero direction components. Distances are in units of the direction length.
- Coordinates must be finite.

## Acceptance
- Every query matches brute force on random data, including empty sets, identical items, axis-aligned rays and random edits (`tests/brute_force.rs`).
- `cargo run --release -p thrust-spatial --example measure` prints timings.

Measured 2026-12-23 on an i7-12700K, one thread, 100 000 items, one run of nine repetitions, median: hash rebuild 2.3 ms, BVH build 30 ms, BVH refit 0.6 ms. Per query: hash radius 0.46 us, BVH box 0.52 us, BVH closest ray 1.1 us, dynamic tree box 1.2 us, octree box 2.5 us, k-d nearest 0.56 us, against 61 us for a full scan.
