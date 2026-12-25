# 067 Digging

## Goal
Ground the player can dig, fill and tunnel through, in a world without an end, on every renderer and with the same contacts as other ground.

## Interface
`Soil` in `thrust-voxel`. It knows nothing of renderers or physics.
- `Soil::new(desc, ground)` takes a function from a place to a `Sample`: the distance to the surface in metres, negative inside, and a kind from 0 to 255. Such a function makes hills and caves. `Ground::steepness` is the most the distance changes per metre, 2 by default. When it is too low, chunks with a surface can be left out.
- `dig(&brush, may)` removes, `fill(&brush, kind)` adds, `paint` changes the kind. A `Brush` is a ball, a capsule or a turned block. `may` protects kinds like bedrock. The answer tells the volume moved per kind, for the bag of the player.
- `strike(from, way, reach)` finds where a tool hits, with normal and kind. `is_solid` asks for a place.
- `follow(&centers, reach)` chooses the chunks around players. `next_task` gives the most urgent one, changed ground first, then the nearest. `Task::build` runs on any thread. `accept` tells whether the result is still wanted. `gone` lists chunks to remove.
- `Built::parts` has one mesh per kind, a game gives each a material. `Built::solid` with `RigidBodies::add_solid` and `remove_solid` of `thrust-physics` makes it carry bodies, ropes, cloth and soft bodies.
- `save` and `load` hold only changed chunks, for `064-saves.md` or a network.

## How it works
- 32³ samples a chunk with a distance in 1/32 of a voxel and a kind, 64 KB. Only changed chunks are kept, all others come from the function.
- Surface nets: one point in each cell the surface passes, at the middle of its crossings. Neighbours compute the points at their border from the same samples, so there are no gaps.
- Chunks far from the surface are recognized by one sample.
- Texture coordinates come from the axis a face looks along most, in metres.

## Limits
- `most_chunks` around players and `most_changed` for ever, 1024 by default, which is 64 MB. A dig beyond that is refused and changes nothing.
- Details smaller than about two voxels disappear, edges get round.
- Kinds meet in a hard line, one voxel wide.
- No coarser chunks far away yet: use the terrain of `004-gpu-driven-rendering.md` there.
- Ground that is cut off stays in the air.

## Cost
Measured beside other programs, 12th Gen Intel(R) Core(TM) i7-12700K, voxels of 0.25 m, one thread: a dig with a radius of 1.5 m 0.74 ms, a rebuilt chunk 1.06 ms, 2 chunks a dig. The function of the ground decides more than the rest: in the example with six waves the slowest dig with all its chunks took 35 ms on the thread of the frame, so build tasks on other threads. The first dig in a chunk asks the function for all its samples at once. `cargo test --release -p thrust-voxel cost -- --ignored --nocapture`.

## Acceptance
Headless tests: a ball over chunk borders is closed, has its volume within 2 % and normals within 12 degrees. A tunnel gives its volume within 2 %. A body falls into a new hole, a rope falls when its ground is gone. Damaged saves are refused. `--example digging` of `thrust-render` shows a tunnel.
