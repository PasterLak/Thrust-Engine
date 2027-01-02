# 067 Digging

## Goal
Ground the player can dig, fill and tunnel through, in a world without an end, on every renderer and with the same contacts as other ground.

## Interface
`Soil` in `thrust-voxel`. It knows nothing of renderers or physics.
- `Soil::new(desc, ground)` takes a function from a place to a `Sample`: the distance to the surface in metres, negative inside, and a kind from 0 to 255. Such a function makes hills and caves. `Ground::steepness` is the most the distance changes per metre, 2 by default. When it is too low, chunks or blocks with a surface can be left out.
- `dig(&brush, may)` removes, `fill(&brush, kind)` adds, `paint` changes the kind. A `Brush` is a ball, a capsule or a turned block. `may` protects kinds like bedrock. The answer tells the volume moved per kind, for the bag of the player.
- `strike(from, way, reach)` finds where a tool hits, with normal and kind. `is_solid` asks for a place.
- `follow(&centers, reach)` chooses the chunks around players. `next_task` gives the most urgent one, changed ground first, then the nearest. `Task::build` runs on any thread. `accept` tells whether the result is still wanted. `gone` lists chunks to remove, a coarse one only when all finer ones in its place are built.
- `SoilDesc::levels` adds rings of coarser chunks, each twice as wide with voxels twice as large. `reach` is the radius of the finest one. `Key` names a chunk by level and place. A dig shows at every level. Only level 0 is meant for contacts.
- `SoilDesc::look`: `Separate` gives one mesh per kind. `Layered` gives one mesh for every eight kinds with their shares in the vertices, for a `LAYERED` material of `thrust-render` (`034-strategy-worlds.md`), so kinds blend by their heights. `RELIEF` on that material keeps the texture on things that move.
- `loosen(&brush, most)` after a dig returns what lost its hold, up to `most` voxels each, cut out of the ground: meshes around the centre of mass, volume per kind and `points` for `Shape::hull`. Larger pieces stay.
- `Built::parts` has one mesh per kind, a game gives each a material. `Built::solid` with `RigidBodies::add_solid` and `remove_solid` of `thrust-physics` makes it carry bodies, ropes, cloth and soft bodies.
- `save` and `load` hold only changed chunks, for `064-saves.md` or a network.

## How it works
- 32³ samples a chunk with a distance in 1/32 of a voxel and a kind, 64 KB. Only changed chunks are kept, all others come from the function.
- Surface nets: one point in each cell the surface passes, at the middle of its crossings. Neighbours compute the points at their border from the same samples, so there are no gaps.
- Chunks of different levels do not share points. With more than one level every chunk has one more row of cells on all sides, sunk by 0.75 voxels, which closes the gaps under the surface. `Built::solid` leaves it out.
- Loose pieces: all ground around the brush was held before the dig. So the parts around it grow side by side, and the search ends when one is left. It costs as much as the smaller piece.
- Chunks far from the surface are recognized by one sample. In the others one sample speaks for a block of 4³ voxels that `steepness` keeps further away than 4 voxels, where the distance is cut off anyway. The meshes are the same to the byte (`far_ground_is_left_out_without_a_trace`).
- Texture coordinates come from the axis a face looks along most, in metres.

## Limits
- `most_chunks` around players and `most_changed` for ever, 1024 by default, which is 64 MB. A dig beyond that is refused and changes nothing.
- Details smaller than about two voxels disappear, edges get round.
- `Separate` kinds meet in a hard line, one voxel wide. `Layered` needs the main renderer.
- A change of level is not blended. A loose piece collides as its hull, and an island in the air that was never held falls only when a dig parts it.

## Cost
Measured beside other programs, 12th Gen Intel(R) Core(TM) i7-12700K, voxels of 0.25 m, one thread: a dig with a radius of 1.5 m 0.67 ms, a rebuilt chunk 0.51 ms, 2 chunks a dig. The function of the ground decides more than the rest: in the example with six waves the slowest dig with all its chunks took 35 ms on the thread of the frame, so build tasks on other threads. The first dig in a chunk asks the function for all its samples at once. Looking for loose pieces after a dig of 1.5 m takes 0.23 ms when nothing falls. With 4 levels and a reach of 16 m, 244 chunks and 207 000 triangles cover 256 m. `cargo test --release -p thrust-voxel cost -- --ignored --nocapture`.

Chunks are found through `QuickMap` of `thrust-core`, which mixes eight bytes with one multiplication and is meant for keys that no stranger chooses. Against the map of `std`, medians of two series of six runs in turn: parting a loose piece takes 27 % and 46 % less time, following a player who moves 48 % and 56 % less. A dig and a rebuilt chunk take the same time as before.

## Acceptance
Headless tests: a ball over chunk borders is closed, has its volume within 2 % and normals within 12 degrees. A tunnel gives its volume within 2 %. A body falls into a new hole, a rope falls when its ground is gone. Heights at 1500 places over four levels show no hole and err by less than 5 cm and 1.2 % of the distance. A pillar cut in two drops its top with the right volume. Damaged saves are refused. `--example digging` of `thrust-render` shows a tunnel.
