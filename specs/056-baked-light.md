# 056 Baked light

## Goal
Light that bounces, for renderers without rays: rooms are lit by what comes through the window and by what lamps throw at the walls, and light stays in its room. Old PCs and phones get it for a few texture reads.

## Interface
`bake(&SceneDesc, &AssetStore, &BakeDesc)` in `thrust-scene` runs on the CPU, at build time or behind a loading screen. `BakeDesc` has the box, the distance between probes, rays, bounces, and `suns`, the directions of the light to prepare. `BakedLight::to_bytes` and `from_bytes` make a file. `SceneDesc::baked` gives it to the renderer. Baking is not available in a browser, loading is.

## Probes
- A regular grid of at most 262144 probes. Every probe looks along 2048 even directions. Every hit is lit by the sun and lamps with a shadow ray, and from the second bounce on by the probes of the bounce before.
- Light is kept in layers: sky, lamps, lamps of the night, and one per direction of the sun. A layer is a color with a common exponent and a mean direction, 8 bytes per probe. Layers are free to change in strength, so clouds, moon and hours need no new bake. Between two baked directions of the sun the two nearest are mixed.
- A probe knows how far it is to a wall along six axes, up to one cell, 5 bits each. A corner of the cell counts only if no wall is between it and the shaded point. So thin walls hold light even when the cell is wider than the wall.
- Probes inside of solid things see back faces. They have no share, and take the light of their neighbours for the case that nothing else is left.
- Still, solid instances cover and reflect. Leaves, glass, water and cut-out materials do neither. Color is that of the material times the mean of its texture. Glowing materials give no light, place a lamp for them.

## In the renderer
- `Daylight` in `thrust-raster` mixes the layers for the current sky into one texture, three texels per probe: color, direction with the share of open sky, walls. It works on 2048 probes per frame when the day passes, and on all of them after a jump of more than a quarter.
- The texture takes the place of the roof table, so no more texture units are needed and `Quality::roofs` is not used in a scene with baked light.
- The pixel reads eight probes and evaluates a narrow or wide lobe around the mean direction. Reflections that see no sky use the mean color. Outside of the box the light is that of the open sky, with a soft edge of one cell.
- Exposure is the logarithmic mean of walls and visible sky in the direction of the view.
- Direct light and its shadows stay live. Moving things are lit by the probes, but throw no bounced light. `set_lamp` does not change what is baked.
- `thrust-metal` ignores baked light, as it does roofs. Rays ignore it too, they have the real thing.

## Measured
RTX 3060 Ti and i7-12700K, example `baked`: two rooms of 10 x 6 m, 7200 probes 0.4 m apart, five directions of the sun.
Baking takes 3 to 4 s with 2048 rays and four bounces and gives 478 KB. The OpenGL frame at 1280x720 grows from 0.31 to 0.47 ms, the GPU part from 0.24 to 0.40 ms. While six hours pass in ten seconds the CPU part is 0.67 ms, otherwise 0.06 ms. The mean difference from the ray traced pictures falls from 40.2 to 17.6 of 255, most of the rest is a different exposure.

## Limits
Shadows of bounced light are as soft as a cell: there is no dark line where a ball touches a table. Walls that stand at an angle inside of a cell are met only along the axes.

## Acceptance
- Tests of `thrust-scene`: less than 2 % of the light passes a wall of 10 cm with cells of 40 cm, a closed room keeps the energy of its lamp, open ground sees the whole sky, the file round trip is exact.
- `cargo run --release -p thrust-gl --example baked` compares with the ray traced renderer and fails when the mean difference is above 20 of 255 or above 60 % of that without baked light. `--es` runs the version for phones.
