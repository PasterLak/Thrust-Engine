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
- `thrust-physics` is headless and deterministic. `Cloth` is a grid with position-based constraints, fixed substeps of 1/480 s and one attached edge. `ClothDesc::edge` points along that edge: down a pole for a flag, along a line for washing.
- Forces: gravity, pressure along the surface normal and friction from the air speed relative to each cell. Gusts and travelling eddies approximate vortex shedding, no fluid is solved.
- A reach limit per row stops stretch. The pole is a cylinder collider. Self-collision is not handled.
- Cost: about 0.8 ms of CPU per frame for 1485 particles on an i7-12700K. `cost_per_frame` in the tests prints it. The demo pauses cloth beyond 100 m.
- `SceneMesh::flexible` marks a deforming mesh, `Renderer::pose` gives its vertices, the GPU copies them, refits the structure and keeps old positions for motion vectors. A pose that nobody asks for costs nothing: after `pose` a mesh is uploaded, copied and refitted for two frames, the second clears its motion. Ask only for the meshes that change.

## Water
- The primary ray that meets water in less than 7 m of depth continues as one refracted ray and shades the real bed.
- Colour is absorbed over the path. Caustics, algae and foam are procedural.
- Waves come from an inverse FFT of a wind spectrum: three tiles of 256x256 with 93, 17.3 and 3.1 m sides, turned against each other so nothing repeats. Sideways motion sharpens crests, foam grows where the surface folds and fades after. Slopes lost to filtering become roughness.
- Where the refracted path is shorter than 0.3 m the water surface fades into the wet bed. A thin film of water with foam runs up the beach, so the shoreline has no hard edge.

## Ground transitions
- `MaterialFlags::BLENDED` marks strips such as roads and trails. `uv.x` is the distance in metres beyond the paved edge, negative inside, `uv.y` runs along the strip. Textures use world coordinates.
- `Material::base` is the terrain material below, `Material::verge` the width of the gravel band. The shader mixes paving, gravel and terrain by noise and height, one mesh covers all three.
- `MaterialFlags::TARMAC` mixes two rotated samples and broad tone, and takes cracks from the next material, a scanned cracked surface shown only in random patches. No pattern repeats.
- Strips choose layers and puddles by the interpolated vertex normal, never the face normal, so triangles stay invisible. Builders write the terrain normal into strip vertices. At their outer edge strips take the normal of the terrain below by a short ray, so both sides of the seam choose the same layer. Beds under trees use the same blending, so every edge fades into the terrain.

## Sky
- The sky map is 1536x1536. Each frame computes 1/16 of it and averages it with earlier passes.
- Clouds sample a tiling 64x64x64 noise stored as a 528x528 atlas (1 MB). `cloud_noise.slang` fills it on reset.
- Low clouds vary in cover and height. Light uses four scattering orders with a forward and a backward lobe. Thin edges near the sun show iridescence, high ice clouds a 22 degree halo.

## Northern lights
- `Environment::aurora` is the brightness of curtains marched in the sky map, seen only when the sun is below the horizon. Water, bounce light and clouds receive them from the map.

## Snow
- `Environment::snow` (0 to 1) covers every surface open to the sky by its slope, `Environment::snowfall` draws flakes fixed to world cells like rain. No scene data changes with the season.
- `snow.slang` gives soft relief, grains that flash as single ice facets in direct sun and worn wheel ruts on `BLENDED` strips. Footprints press deeper. `CLOTH` stays free of snow.
- `Motion::Blanket` shows a mesh of piled snow and raises it with the cover, `Motion::Wilt` shrinks plants under it, `Motion::Shed` drops leaves tree by tree.

## Strategy worlds
- `PAINTED` materials carry colour, roughness and metal in the vertex. The tint of an instance colours the painted share, `Material::color` scales that tint, `verge` is the share of the snow cover it takes. `uv_scale` below 1 is the saturation. With `WEATHERED` dirt gathers at the foot of the model and grain and streaks break up the colour. With `RUSTED` the alpha of the tint is the share of rust, spread by noise.
- `GILDED` on a painted material adds light of its own: colour times `Material::emissive`, measured against the exposure, so 1 stays as bright by day and by night. The surface still takes sun and shade.
- `SHEER` on a painted material makes the alpha of the tint its opacity where it is seen through the surface of the sea. What lies behind is estimated from the depth of the water as a sandy floor: a second ray cost 0.1 ms on every frame, even without water. Above the water the surface is solid.
- `LAYERED` ground blends eight layers. `layers` packs their weights into the vertex, six bits each. `Material::base` names the first of eight materials: colour texture with a height in alpha (`cutout`), `uv_scale`, `verge` (how far the height decides), `emissive` (strength of the fine normals), `RELIEF` (projected from three sides). The ground material itself has the fine normal map, a broad tone in `height` and the wet band above the sea in `verge`.
- `Renderer::recolor` changes the colour of a material. `tint`, `hide` and `replace` change a still instance: at most 2048 records are copied per frame, the rest waits.
- `Crowd::trim` names the members in use, counted from the first. The rest is not sent, animated or built into the structure of the scene, so a pool of moving parts belongs at the end of the crowd and gives out its lowest free members first.
- `Renderer::set_shroud` lays a grid of visibility over the world. The last pass darkens the picture by it, so exposure and denoising do not see it. `shade` compares rows and sends only the changed ones.
- `Material::color` of the `SEA` material scales the colour of the water body, white keeps the ocean.
- `Environment::sun` and `moon` replace the directions that follow from the hour.

## Volumes
- `Renderer::set_volumes` takes the `VolumeEmitter`s of the moment: smoke, steam, dust, fire. A kind is only numbers, never engine code: where it starts, direction, reach, radius, spread, speed, how far the wind carries it (`drift`) and a `VolumeMedium` with colour, density and glow. The default is chimney smoke.
- `volumes.slang` marches each plume near the ray, lit by sun and sky. Glow fades towards the end of the reach and lights only the plume itself: a fire also needs a `LightSource`.
- The CPU drops emitters outside the view or further than 200 radii and sorts the rest, nearest first. The GPU gets at most 64 (14 KB for both frame copies) and stops once nothing behind shows through. A frame allocates nothing, an empty list costs nothing. ThrustVillage at 1920x1080 on an RTX 3060 Ti: the compose pass fell from 1.90 to 1.52 ms against the earlier loop over every chimney of the scene, with the same picture.
- Plumes are seen by primary rays only, not in reflections, and cast no shadows on the scene.
- Liquids and particles are other kinds of matter and are not built. They get their own renderer when a project needs one.

## Conifers
- `Detail::Conifer` turns each scanned needle card into one or two opaque tapered triangles, coloured from an opaque texel, and keeps the twigs. Needles need no alpha test.

## Rain
- Drops, splashes and puddle rings are fixed to world cells and hidden under roofs. Birds and wires are shadowless so they leave no dry spots in the shelter map. Nothing moves with the camera. Drops and splashes are drawn after upscaling at output resolution.
- Compose stores a history weight in the alpha of `hdr`, so rings in puddles stay sharp.

## Glare
- Irregular fine rays and a soft halo, no lens ghosts. Strength falls when the light is away from the view centre, for lamps down to 10 %.
- Fog picks one lamp per cell and traces its shadow.

## Wind
- `Environment::wind_heading` is the one wind direction. Waves, grass, trees, rain, clouds, fog and cloth all follow it. Applications feed the same heading to `Wind`.

## Rooms behind windows
- `MaterialFlags::WINDOW` marks glass. `Material::rooms` is the range of `SceneDesc::rooms` a pane may show. Each pane picks one by its position, may mirror it and tints cloth and wallpaper. A range of one room is shared by all its panes, as in a church hall.
- A `Room` is real geometry with `Visibility::Interior`, built once away from the scene. `windows.slang` maps the view ray into it and traces only interior geometry. Only visible panes pay for it, reflections and bounce rays see a flat glow.
- `Renderer::bake_rooms` path-traces light once with six bounces into a 32x18x28 grid per room, six directions, one set for the lamp and one for the sky. A room takes 774 KB. `SceneDesc::room_light` takes the result. Without it rooms have direct light only.
- Shadows of the lamp, highlights, sunlight through the pane, contact shadows and mirrors are computed per frame, so rooms follow the time of day.
- `MaterialFlags::CLOTH` lets light through curtains.
- Rain on a pane bends the view ray: three sizes of still drops and thin running trails. Nothing is darkened.

## Tracks
- `Renderer::tread` adds a footprint, the last 64 are kept. Soft ground is pressed in, paving gets wet prints when `Footprint::wet` is above 0.
- `Renderer::splash` throws drops, rings and foam from a point on water, scaled by `Splash::strength` (1 is a step). The last 8 are kept. Applications call it for steps and for bodies that cross the surface.
- `Motion::Grass` marks lawns that bend. `Renderer::stand` gives the walker. Six pooled copies of the nearest patches are deformed on the GPU, at most one rebuilt a frame and only while something moves.
- `set_ruts` creates one picture over the whole map for the tracks of many vehicles. `Ruts::press` stamps oriented rectangles into it, `Ruts::fade` lets the two channels, snow and loose ground, fade. Layered ground reads it as depth.

## Light through thin things
- Leaves let 32 % of sun rays through, so shade under trees is soft.
- `MaterialFlags::WAX` glows from the inside below `Material::verge`, the height of the flame.

## Rigid bodies
- `RigidBodies` wraps `rapier3d` behind engine types: a terrain grid, fixed boxes, one walking capsule and dynamic balls or convex hulls. Headless, fixed substeps of 1/120 s, poses are interpolated.
- Bodies start asleep and cost nothing until touched. `advance` reports only bodies that moved.
- Only small, light things are dynamic. Heavy objects stay fixed.
- `Motion::Guided` marks an instance placed by the CPU, `Renderer::guide` moves it or hides it with `None`. Until the first call it stays at its scene transform.
- The lowest bit of the depth value marks pixels of guided instances in motion. The upscaler drops history where such a pixel was in the last frame and is gone now, so nothing trails behind.
- Water lies at height 0. `BodyDesc::buoyancy` above 1 floats.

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
- Rigid body tests cover pushing, walls, sleep and floating.
- Cloth tests cover rest, gale, stretch, determinism and frame-rate independence.
