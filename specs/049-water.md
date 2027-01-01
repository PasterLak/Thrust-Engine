# 049 Pouring water

## Goal
A few buckets of water that pour, fill vessels to the right level, spill over and carry or sink things. The picture of the sea (013) and wet ground are separate, things that float on it are below.

## Interface
- `RigidBodies::add_water(&WaterDesc)`: `spacing` between drops, `most` of them, `density`, `thickness` (0 to 0.5, honey is high) and `friction` on walls. A drop holds `spacing`³ of water.
- `fill` puts drops into a box, `pour` lets a round stream out for `delta` seconds, `drain` takes away drops a program names. `water_drops` gives their places, `water_moves` says whether the surface has to be made again.
- `Skin` makes the surface within a fixed box: `wrap(drops)` counts and `quads` gives four corners with normals each. A flexible mesh with as many quads shows it, unused ones shrink to a point.
- `Renderer::reshape(mesh, part)` is `pose` for meshes whose triangles are others in each frame. The ray structure is built again, not refitted.

## Solver
- Position based fluid: each step of the world (120 a second) finds pairs of drops nearer than 2 spacings, then 3 sweeps push drops apart until the density fits. Only pressure, no pull, so water does not cling.
- A wall counts as the half space behind its nearest point. Without that, water would be too dense along walls. Drops on two sides of a wall do not feel each other, so walls may be thinner than a drop.
- `RigidBodies::measure_solid` gives a mesh of `add_solid` a distance field (012). Drops, cloth, ropes and soft bodies then ask the field instead of the triangles, so the cost does not grow with them. 1584 drops in a bowl of 960, 8000 and 40 000 triangles take 2.2 ms a frame with a field and 7.7, 30 and 128 ms without (`cost_of_water_in_a_bowl`, one core of an i7-12700K).
- Pressure and contact push bodies with the same impulse. Floating and sinking follow from that, `BodyDesc::buoyancy` stays 0.
- A drop leaves a step at most 0.4 m/s faster than it came in, which stops drops from being shot out of tight corners.
- Still water sleeps after a second and costs a search of its bounds.

## Cost
An i7-12700K, a falling block of water at 60 Hz, `cost_of_water`. Several cores need the feature `cores` and `RigidBodies::use_cores`, any number gives the same drops:

| Drops | One core | Four cores | Eight cores | Surface, one core |
|---:|---:|---:|---:|---:|
| 1000 | 0.9 ms | 0.8 ms | 0.7 ms | 0.7 ms |
| 4000 | 3.8 ms | 2.2 ms | 2.0 ms | 1.8 ms |
| 8000 | 8.1 ms | 3.9 ms | 3.5 ms | 2.9 ms |

Of 8000 drops on eight cores, 0.4 ms sort the drops and 0.5 ms meet walls and things on one core.

## Sea
- `RigidBodies::set_swell` makes bodies ride the waves of the picture instead of the flat `Surroundings::water`. `SwellDesc` takes `wind` and `heading` of the `Environment`. Give `Swell::go` the time of the first view once, after that the steps count on.
- `Swell` transforms the first layer of the spectrum in `sea_transform.slang` with the same random numbers, 128x128 cells for 93 m. The two short layers move nothing. Constants in both places must stay equal.
- Two sheets 0.1 s apart are kept, a height lies between them. Only time decides the waves, not the path to it, so a copy or another PC with the same `sin` gets the same sea.
- `Swell::at` gives height and speed of the water at a place, for bodies, boats and cameras of a program without physics too.
- A body is lifted at the middles of its eight parts, so it leans with the slope. Water resists heave more than drift. A body at the surface never sleeps.
- `RigidBodies::dips` lists bodies that fell into the water in this frame, once each, for `Renderer::splash` and sounds. `afloat` lists those at the surface for `Renderer::stir_water`. Both work without a swell.
- Cost on one core of an i7-12700K, `cost_of_swell`: 0.47 ms each 0.1 s and 0.15 us a point. 400 KB.
- Not covered: the picture calms waves near the shore, bodies do not know the depth. Use `strength`. Waves are 1.5 cm high at wind 0.2 and 14 cm at wind 1 (root mean square), there are no storms and the drawn surface stays a plane.

## Limits
- Gaps smaller than a spacing stay dry. A thing that lies flat on the bottom has no water below it and is not lifted.
- A thing that floats keeps the water awake.
- Drops beyond the box of the skin are not shown. The surface moves without motion vectors of its own.

## Acceptance
- Tests: a tank fills to within 8 % of the right level through walls of 1 cm with drops of 4 cm and loses less than 3 %, a full tank spills the rest, wood floats and iron sinks, the skin holds the volume of the drops within 10 %.
- Swell: cells equal the sum of all 65 536 waves within 1 mm, places between them within 7 mm. A raft follows waves of 15 cm within 2 cm and leans at most 1.8 times their slope. A fall into water is told once.
- `cargo run --release -p thrust-render --example swell`: rafts, boxes and beams on the sea.
- `cargo run --release -p thrust-render --example water -- --check --validation`.
