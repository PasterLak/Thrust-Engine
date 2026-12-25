# 049 Pouring water

## Goal
A few buckets of water that pour, fill vessels to the right level, spill over and carry or sink things. The sea (013) and wet ground are separate.

## Interface
- `RigidBodies::add_water(&WaterDesc)`: `spacing` between drops, `most` of them, `density`, `thickness` (0 to 0.5, honey is high) and `friction` on walls. A drop holds `spacing`³ of water.
- `fill` puts drops into a box, `pour` lets a round stream out for `delta` seconds, `drain` takes away drops a program names. `water_drops` gives their places, `water_moves` says whether the surface has to be made again.
- `Skin` makes the surface within a fixed box: `wrap(drops)` counts and `quads` gives four corners with normals each. A flexible mesh with as many quads shows it, unused ones shrink to a point.
- `Renderer::reshape(mesh, part)` is `pose` for meshes whose triangles are others in each frame. The ray structure is built again, not refitted.

## Solver
- Position based fluid: each step of the world (120 a second) finds pairs of drops nearer than 2 spacings, then 3 sweeps push drops apart until the density fits. Only pressure, no pull, so water does not cling.
- A wall counts as the half space behind its nearest point. Without that, water would be too dense along walls. Drops on two sides of a wall do not feel each other, so walls may be thinner than a drop.
- Pressure and contact push bodies with the same impulse. Floating and sinking follow from that, `BodyDesc::buoyancy` stays 0.
- A drop leaves a step at most 0.4 m/s faster than it came in, which stops drops from being shot out of tight corners.
- Still water sleeps after a second and costs a search of its bounds.

## Cost
One core of an i7-12700K, a falling block of water at 60 Hz, `cost_of_water`:

| Drops | Physics | Surface |
|---:|---:|---:|
| 1000 | 0.9 ms | 0.9 ms |
| 4000 | 3.8 ms | 2.3 ms |
| 8000 | 7.9 ms | 3.2 ms |

## Limits
- Gaps smaller than a spacing stay dry. A thing that lies flat on the bottom has no water below it and is not lifted.
- Drops do not feel soft bodies or cloth. A thing that floats keeps the water awake.
- One core only.
- Drops beyond the box of the skin are not shown. The surface moves without motion vectors of its own.

## Acceptance
- Tests: a tank fills to within 8 % of the right level through walls of 1 cm with drops of 4 cm and loses less than 3 %, a full tank spills the rest, wood floats and iron sinks, the skin holds the volume of the drops within 10 %.
- `cargo run --release -p thrust-render --example water -- --check --validation`.
