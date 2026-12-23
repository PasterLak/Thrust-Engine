# 013 Living scene

## Goal
Features proven in ThrustVillage that every project can reuse, with their costs and limits.

## Units
One unit is one metre in every scene, shader and simulation. Scanned models keep their native scale within natural variation. Eye height, doors, steps and tools use real dimensions, so a VR view needs no rescaling.

## Terrain detail
- A quadtree of tiles, 64 cells each, from 32 m to 4096 m wide. All levels are built and simplified once at load.
- Every frame `animate.slang` picks the level per tile from the eye distance and clears the instance mask of the others. The CPU does no work.
- `Motion::Detail` carries size, range and whether the tile is the finest or coarsest level.

## Cloth
- `thrust-physics` is headless and deterministic. `Cloth` is a grid with position-based constraints, fixed substeps of 1/480 s and one attached edge.
- Forces: gravity, pressure along the surface normal and friction from the air speed relative to each cell. Gusts and travelling eddies approximate vortex shedding, no fluid is solved.
- A reach limit per row stops stretch. The pole is a cylinder collider. Self-collision is not handled.
- Cost: about 0.8 ms of CPU per frame for 1485 particles on an i7-12700K. `cost_per_frame` in the tests prints it. The demo pauses cloth beyond 100 m.
- `SceneMesh::flexible` marks a deforming mesh, `Renderer::pose` gives its vertices, the GPU copies them, refits the structure and keeps old positions for motion vectors.

## Water
- The primary ray that meets water in less than 7 m of depth continues as one refracted ray and shades the real bed.
- Colour is absorbed over the path. Caustics, algae and foam are procedural.

- Where the refracted path is shorter than 0.3 m the water surface fades into the wet bed. A thin film of water with foam runs up the beach, so the shoreline has no hard edge.

## Ground transitions
- `MaterialFlags::BLENDED` marks strips such as roads and trails. `uv.x` is the distance in metres beyond the paved edge, negative inside, `uv.y` runs along the strip. Textures use world coordinates.
- `Material::base` is the terrain material below, `Material::verge` the width of the gravel band. The shader mixes paving, gravel and terrain by noise and height, one mesh covers all three.

## Sky
- The sky map is 1536x1536. Each frame computes 1/16 of it and averages it with earlier passes.
- Clouds sample a tiling 64x64x64 noise stored as a 528x528 atlas (1 MB). `cloud_noise.slang` fills it on reset.
- Low clouds vary in cover and height. Light uses four scattering orders with a forward and a backward lobe. Thin edges near the sun show iridescence, high ice clouds a 22 degree halo.

## Rain
- Drops, splashes and puddle rings are fixed to world cells and hidden under roofs. Birds and wires are shadowless so they leave no dry spots in the shelter map. Nothing moves with the camera. Drops and splashes are drawn after upscaling at output resolution.
- Compose stores a history weight in the alpha of `hdr`, so rings in puddles stay sharp.

## Glare
- Irregular fine rays and a soft halo, no lens ghosts. Strength falls when the light is away from the view centre, for lamps down to 10 %.
- Fog picks one lamp per cell and traces its shadow.

## Windows
- Rooms are traced analytically: five kinds of furniture, wallpaper, lamps, curtains and things on the sill come from one seed. Bounce rays use a flat average.

- `MaterialFlags::HALL` turns a window into a view of one large church hall with pews, a chandelier and windows on the far side.

## Footsteps
- `Clip` reads 16-bit WAV, `Playhead` plays it at any pace. The demo mixes two CC0 recordings per step by surface and wetness, and does not repeat a recording twice in a row where a surface has several. Gravel and mud have one each and vary only in pitch, tone and level.

## Settings and neural rendering
- `Settings::filter` selects a picture filter applied after tone mapping, `filter_strength` mixes it with the plain image. Quality presets belong to the application.
- `Settings` switches upscaler, global illumination, reflections, contact occlusion, volumetric light, fog, relief and edge smoothing without a restart.
- DLSS uses NGX directly and is off by default. Missing files or an unsupported GPU return an error and keep the built-in path.
- Neural rendering runs after post-processing at its own scale. The vendor library is loaded from `neural/` beside the executable, else from `third_party/sdk/dlss/neural`. On an RTX 3060 Ti it costs about 8 ms at 50 % scale and 24 ms at 100 %.
- Vendor libraries and modified copies are never committed or published.

## Acceptance
- The demo at 1920x1080 stays above 60 fps on an RTX 3060 Ti in `--bench`.
- No validation messages in `--shots` with `--validation`.
- Cloth tests cover rest, gale, stretch, determinism and frame-rate independence.
