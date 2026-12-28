# 053 Open worlds

## Goal
A land without a loading screen: its ground, roads and plants are made or read in tiles around the eye, within fixed memory and without a missed frame. `031-large-worlds.md` keeps far places exact, `Ground` there is for whole planets.

## Tiles
`Tiles<Host>` in `thrust-scene` keeps a quadtree of tiles around the eye. It knows neither a renderer nor files.
- `TileDesc`: side of the smallest tile in metres, number of levels, `reach` (a tile splits when the eye is nearer than half its side times `reach`), `far`, `most` tiles in memory, threads and tiles prepared in a frame.
- The program gives a function that makes the content of a `TileSpot` on a thread of the tiles: compute it or read it from disk.
- `TileHost::prepare` uploads the content. It returns nothing when the upload limit of the frame is used up and is asked again in the next one. `show` adds or removes instances, `release` frees the rest.
- `Tiles::follow(eye, host)` runs once a frame. `finish` waits until everything wanted is there, for a start or a jump. `clear` takes all away.
- A tile gives way only when all tiles that replace it are ready, so there is neither a hole nor two tiles at one place. Large tiles at the edge come before small ones nearby.
- When more than two thirds of `most` would be wanted, `reach` shrinks: the picture gets coarser, memory stays.
- With no threads one tile is made in each frame on the calling thread.

## Ground
`turf(corner, side, cells, skirt, ground)` makes the mesh of a tile from any height function. Neighbours of one level share heights and normals exactly, a skirt hides the step to a coarser neighbour. `rolling` is smooth noise for hills. For bodies, `RigidBodies::follow_ground` takes the same function.

## Roads
- `Roads::add` takes a `Road`: places on the map, width, shoulder and the length over which hills are smoothed. The curve goes through all places. A road that starts or ends on an older one meets it at its height.
- `Roads::press` shapes the ground: level under the road, blended over the shoulder. With a margin the ground sinks 12 cm below the road, so coarse triangles do not break through.
- `Roads::strip` is the mesh of the roads in a tile, with metres across and along as texture coordinates. `walk` gives the place at a distance along a road, `away` the distance to the nearest edge, known up to 32 m.

## Placement
A `Rule` plants one kind of thing: spacing, share, limits for steepness, height and distance from the road, patches with their size and share of the land, sizes and how far it leans with the slope. The same seed gives the same plants in any tile and at any level, so a far simple tree stands where the near one will.

## Limits
- A new level appears at once, without a blend. Tiles hold still things, moving ones are the task of the program.
- Rules do not know each other: a bush may stand in a rock. Roads have no bridges and no markings at crossings.
- Height does not count for the distance, so a high flight loads fine tiles below.
- Added meshes are traced, not drawn by the raster path of `thrust-render` (`018-dynamic-scene.md`).

## Measured
RTX 3060 Ti and i7-12700K, 1280x720, example `wandering`: about 200 tiles, up to 69 000 instances, 43 MB for ground and roads with their structures. A frame takes 3.9 ms, 5.1 ms in 99 % and 9.8 ms at most. `follow` with the host takes 0.04 ms, 3.2 ms in 99 % and 8.0 ms at most, when many plants change at once. In a third of the frames some tile was still coarser than wanted.

The choice of tiles alone, 352 tiles while new ones arrive every frame: 18 us a frame (`cargo run --release -p thrust-scene --example measure`). Tiles that stay until their replacement is ready are found from the shown tile up to its parents, never by a walk down the empty tree.

## Acceptance
- Tests of `thrust-scene`: 3000 frames at 126 m/s with and without threads show exactly one tile at every place, also 5 million kilometres from the centre. Plants are equal for one large and 16 small tiles. Roads lie on the ground that they shape.
- `cargo run --release -p thrust-render --example wandering`: 10 km along a road at 120 m/s through hills with woods, with constant memory. With `--measure` it fails when a frame takes longer than 16.7 ms.
