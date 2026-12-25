# 011 Project profiles

## Goal
One engine for very different projects. A profile is a named set of plugins and settings, never a fork or a mode inside the core. Projects can change any part of it.

If a profile needs a special case in a lower layer, the extension interface is wrong and is fixed instead.

## Summary
| Profile | Main load | Network model | Special parts |
|---|---|---|---|
| Voxel sandbox | World data, meshing, streaming | Replication | `thrust-voxel` |
| First-person shooter | Latency, lighting, animation | Prediction with lag compensation | Level streaming |
| Strategy | Unit count, pathfinding | Lockstep | Spatial grid, flow fields |
| VR | Stable frame time, two views | Any | `thrust-xr` |
| Simulation or server | Ticks per second, memory | Any or none | Headless, spec 010 |
| Application | Idle cost | Any or none | Redraw on demand |

## Voxel sandbox
- Voxels are not entities. Chunks are palette-compressed blocks in a dedicated store. Entities are used for creatures, items and players.
- Meshing runs on jobs, merges faces and writes into shared GPU buffers. Edits near the player have priority.
- Chunk acceleration structures are rebuilt under a time budget per frame. Distant chunks use coarser levels.
- Worlds are generated from a seed, so only changed chunks are saved and sent.

## First-person shooter
- Pipelined rendering can be turned off, and input is sampled as late as possible.
- Hit tests on the server use a short, bounded history of positions.
- Levels stream in sections under fixed RAM and VRAM budgets.

## Strategy
- Target: 20 000 active units. Simulation runs at a low tick rate, and rendering interpolates between ticks.
- Units share flow fields and are found through a spatial grid. Decision systems are spread over several ticks.
- Animation is evaluated on the GPU for distant units.

## VR
- OpenXR, through the `openxr` crate. The runtime owns frame timing, so the engine's frame pacer is replaceable from M1.
- A frame has a list of views from the first render graph. Nothing assumes one camera.
- World updates run once, then each eye has its own passes. Multiview does not fit a renderer that finds surfaces with rays (`specs/021-vr.md`). Foveated shading is used where it is measured faster.
- Head pose is read right before a frame is recorded. Temporal history is kept per view.
- A missed frame is a defect. Quality drops automatically before frame time does.

## Application
Nothing is simulated or drawn while nothing changes.

## Acceptance
- One small sample per profile is built in continuous integration, and acts as a test of the architecture.
- A sample links only the crates its profile lists.
- No crate in L0 to L2 names a profile or genre.
