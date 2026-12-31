# 013 Living scene

## Goal
Features proven in ThrustVillage that every project can reuse, with their costs and limits.

## Units
One unit is one metre in every scene, shader and simulation. Scanned models keep their native scale within natural variation. Eye height, doors, steps and tools use real dimensions, so a VR view needs no rescaling.

## Terrain detail
- A quadtree of tiles, 64 cells each, from 32 m to 4096 m wide. All levels are built and simplified once at load.
- Every frame `animate.slang` picks the level per tile from the eye distance and clears the instance mask of the others. The CPU does no work.
- `Motion::Detail` carries size, range and whether the tile is the finest or coarsest level. An instance uses the grid cell it stands in, so houses and cars can have levels too.
- `Motion::Grove` does the same for trees. It also sways them, and `leaves` drops them in winter.
- A terrain material with `verge` above zero shows aerial pictures. `verge` is the half extent of the near one. The material six places later is the near picture, seven places later the far one. The `arm` slot of both pictures holds forest floor in red and bare ground in green. Grass with `verge` takes its tint from there.
- On such terrain the forest floor is grey-brown litter with patches of moss.

## Stream
- `MaterialFlags::SEA | MaterialFlags::WET` is flowing water. `uv.x` is metres across the stream, `uv.y` metres along the flow.
- Ripples and foam move along `uv.y`. Noise picks fast places, which are rougher and carry more foam.
- The bed below is seen through the water and darkens with depth. There is no sea foam at the edge. Snow never lies under it: a snowed bed is drawn as dark wet stones.
- The mesh must be `Visibility::Shadowless`, or the bed lies in its shadow.

## Cloth
- `thrust-physics` is headless and deterministic. `Cloth` is a grid with position-based constraints, fixed substeps of 1/480 s and one attached edge. `ClothDesc::edge` points along that edge: down a pole for a flag, along a line for washing.
- Forces: gravity, pressure along the surface normal and friction from the air speed relative to each cell. Gusts and travelling eddies approximate vortex shedding, no fluid is solved.
- A reach limit per row stops stretch. The pole is a cylinder collider.
- `Cloth::advance_among` lets cloth lie on, wrap and push everything in `RigidBodies`: walls, bodies of any shape and pushers such as fingers. Once a frame each particle and each cell middle near a thing gets a contact plane that moves with it, at most three for each. A point found inside a thing leaves through the side it came in by, so corners neither hold cloth nor let it through. Friction holds cloth in place. Bodies get the opposite push by their mass, with a weak recoil, so a sheet catches a ball.
- Loosened cloth stays within 1.03 of its flat distance from every pin. `Cloth::slack` tells how far a hand has to give way for that.
- Loosened cloth keeps off itself: once a frame a grid of cells finds up to four triangles for each particle, each substep keeps the particle 8 mm on its side of them. `Cloth::keep_off_itself` turns this on for a flag.
- `RigidBodies::way` moves a set of balls, such as a hand, from one place to another and slides it along fixed walls. `RigidBodies::squeeze` tells how deep it is in a movable body, `RigidBodies::lag` how far a held body stays behind the hand.
- `Cloth::loosen` frees the attached edge, `Cloth::pin` holds any particle at a place, `Cloth::nearest` finds the one under a hand. Cloth that lies still without wind rests and costs only the contact search.
- A sheet of 625 particles over a table and a ball costs 0.58 ms per frame, 0.03 ms of it for finding contacts (`cost_among_things`).
- Cost: about 0.8 ms of CPU per frame for 1485 particles on an i7-12700K. `bench.sh all thrust-physics` measures it. The demo pauses cloth beyond 100 m.
- `SceneMesh::flexible` marks a deforming mesh, `Renderer::pose` gives its vertices, the GPU copies them, refits the structure and keeps old positions for motion vectors. A pose that nobody asks for costs nothing: after `pose` a mesh is uploaded, copied and refitted for two frames, the second clears its motion. Ask only for the meshes that change.

## Water
- The primary ray that meets water in less than 7 m of depth continues as one refracted ray and shades the real bed.
- Colour is absorbed over the path. Caustics, algae and foam are procedural.
- Reflections and rays that do not trace the bed take its look from the texture of the material four places before the `SEA` material. Without one the bed is plain sand.
- Waves come from an inverse FFT of a wind spectrum: three tiles of 256x256 with 93, 17.3 and 3.1 m sides, turned against each other so nothing repeats. Sideways motion sharpens crests, foam grows where the surface folds and fades after. Slopes lost to filtering become roughness.
- Where the refracted path is shorter than 0.3 m the water surface fades into the wet bed. A thin film of water with foam runs up the beach, so the shoreline has no hard edge. Stones and beach it has touched keep a shining film for some seconds.
- `Renderer::stir_water` takes the `Stirrer`s of the moment, balls with a place and a radius: hulls, piles, buoys, feet. The water they push away runs as rings and wakes through a height field of 512x512 cells of 0.1 m around the view (`ripples.slang`), fast ones leave foam. At most 256 are watched and the 64 nearest count. The field sleeps 12 s after the last one and then costs nothing.

## Ground transitions
- `MaterialFlags::BLENDED` marks strips such as roads and trails. `uv.x` is the distance in metres beyond the paved edge, negative inside, `uv.y` runs along the strip. Textures use world coordinates.
- `Material::base` is the terrain material below, `Material::verge` the width of the gravel band. The shader mixes paving, gravel and terrain by noise and height, one mesh covers all three.
- `MaterialFlags::TARMAC` mixes two rotated samples and broad tone, and takes cracks from the next material, a scanned cracked surface shown only in random patches. No pattern repeats.
- Strips choose layers and puddles by the interpolated vertex normal, never the face normal, so triangles stay invisible. Builders write the terrain normal into strip vertices. At their outer edge strips take the normal of the terrain below by a short ray, so both sides of the seam choose the same layer. Beds under trees use the same blending, so every edge fades into the terrain.

## Sky
- The sky map is 1536x1536. Each frame computes 1/16 of it and averages it with earlier passes.
- Clouds sample a tiling 64x64x64 noise stored as a 528x528 atlas (1 MB). `cloud_noise.slang` fills it on reset.
- Low clouds vary in cover and height. Light uses four scattering orders with a forward and a backward lobe. Thin edges near the sun show iridescence, high ice clouds a 22 degree halo. Ice clouds are fine streaks along the wind, drawn whatever the cover, and rain hides them.

- `Environment::rainbow` (0 to 1) shows a bow at 42 degrees and a faint one at 52 opposite the sun, laid into fog, so near things stay in front of it and water mirrors it.

## Northern lights
- `Environment::aurora` is the brightness of curtains marched in the sky map, seen only when the sun is below the horizon. Water, bounce light and clouds receive them from the map. The curtains bend, and their sharp side softens with distance, so one seen along its plane does not end in a straight cut.

## Snow
- `Environment::snow` (0 to 1) covers every surface open to the sky by its slope, `Environment::snowfall` draws flakes fixed to world cells like rain. No scene data changes with the season.
- `snow.slang` gives soft relief, grains that flash as single ice facets in direct sun and two worn wheel ruts on `BLENDED` strips, pressed in and crumbling to the paving. Footprints press deeper. `CLOTH` stays free of snow and shelters nothing.
- `SceneDesc::snow` names a material whose albedo and normal map add the fine grain, laid twice at different scale and angle. Without it the relief is noise only.
- `MaterialFlags::PACKED` is for a mesh of driven snow: `uv.x` is the distance to the nearest wheel path and `uv.y` the way along it, both in meters. The shader presses the tread and wears the path down to dark paving, the depth is geometry.
- Snow drifts in under an edge: ground counts as covered only where the shelter map is closed all around, up to a meter away.
- `Motion::Blanket` shows a mesh of piled snow and raises it with the cover, `Motion::Wilt` shrinks plants under it, `Motion::Shed` drops leaves tree by tree.

## Autumn
- `Environment::autumn` (0 to 1) turns leaves of `MaterialFlags::TURNS` yellow to red, each tree and leaf in its own time, and dries the grass. `Motion::Litter` shows a mesh of fallen leaves once autumn passes its share and hides it under snow. `Motion::Bloom` drops flowers in autumn and under snow.
## Volumes
- `Renderer::set_volumes` takes the `VolumeEmitter`s of the moment: smoke, steam, dust, fire. A kind is only numbers, never engine code: where it starts, direction, reach, radius, spread, speed, how far the wind carries it (`drift`) and a `VolumeMedium` with colour, density, glow and `flame`. `puffs` from 0 to 1 breaks a steady plume into single clouds. `seed` also varies how a plume leans and swings, so neighbours never move alike. The default is chimney smoke.
- `volumes.slang` marches each plume near the ray, lit by sun and sky. Glow fades towards the end of the reach and lights only the plume itself: a fire also needs a `LightSource`. `flame` above 0 replaces smoke with tongues that thin out upwards and shift from yellow to red, over a bed of coals. It scales their light, so a fire can die down.
- Rain and snowfall haze has a height of 320 m and covers the sky too, so far mountains fade into it without an outline.
- The CPU drops emitters outside the view or further than 200 radii and sorts the rest, nearest first. The GPU gets at most 64 (14 KB for both frame copies) and stops once nothing behind shows through. A frame allocates nothing, an empty list costs nothing. ThrustVillage at 1920x1080 on an RTX 3060 Ti: the compose pass fell from 1.90 to 1.52 ms against the earlier loop over every chimney of the scene, with the same picture.
- Plumes show in traced reflections and dim the sun on what lies behind them. For this the GPU also gets emitters outside the view, after the visible ones.
- Liquids and particles are other kinds of matter with renderers of their own, `049-liquids.md` and `020-particles.md`.

## Conifers
- `Detail::Conifer` turns each scanned needle card into one or two opaque tapered triangles, coloured from an opaque texel, and keeps the twigs. Needles need no alpha test.

## Rain
- Drops, splashes and puddle rings are fixed to world cells and hidden under roofs. Birds and wires are shadowless so they leave no dry spots in the shelter map. The map skips what is thinner than half a meter, so poles and rails keep neither rain nor snow off the ground. Nothing moves with the camera. Drops and splashes are drawn after upscaling at output resolution. Each 4x4 block of pixels searches the drops and flakes near it once, at most eight are kept.
- Compose stores a history weight in the alpha of `hdr`, so rings in puddles stay sharp.

## Glare
- Irregular fine rays and a soft halo, no lens ghosts. Strength falls when the light is away from the view centre, for lamps down to 10 %. The glare of a lamp has the color of the lamp, a little more saturated.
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
- `Motion::Grass` marks lawns that bend. `Renderer::stand` gives the walker. Fourteen pooled copies of the nearest patches are deformed on the GPU, at most one rebuilt a frame and only while something moves. Distance is measured to the turned square of a patch, the nearest patch goes first.
- `Renderer::press` gives up to eight objects as `Presser` (lowest point and radius). They flatten grass while they lie on it, the grass stands up when they leave.
- `Motion::Sway` plants within 9 m of the walker lean away from the walker and the pressers in `animate.slang`: flowers and weeds most, bushes less, trees only rustle when walked past. Last frame's pressers are kept for motion vectors.

## Light through thin things
- Leaves let 32 % of sun rays through, so shade under trees is soft.
- `MaterialFlags::WAX` glows from the inside below `Material::verge`, the height of the flame.

## Skin
- `MaterialFlags::SKIN` marks living skin, `Material::scatter` is how far red light spreads under it in metres (1.4 mm). Green reaches 0.4 of it, blue 0.22. Both follow the scale of the instance.
- Diffuse light is gathered from 16 points of the screen around a pixel, spread by the normalized diffusion profile and weighted by the real distance between the surfaces (`skin_light.slang`). Reflections stay sharp. Below a fifth of a pixel nothing is gathered.
- Light from behind passes thin parts: one ray finds the way through the body to the sun and one to a lamp, picked by its strength.
- The path tracer walks at random inside the body with coefficients that give the same colour and spread. The `skin` example compares both and fails when skin adds more than 1.5 to the mean difference of a plain surface.
- The blue channel of `arm` scales the highlight of skin, because skin has no metal. Skin maps are read up to four mip levels sharper than the distance asks for, so 8K scans keep their pores.
- `skin_detail.slang` adds uneven blood, freckles, fine lines and grooves in rest space, so they bend with the body. It runs only for directly seen skin.
- `Material::sweat` (0 to 1) covers skin with a wet film and round beads of three sizes (`sweat.slang`). Beads are spheres scattered in rest space and cut by the surface, so they stay on moving skin. Their size follows `scatter`. It can change live with `set_material`.
- `Material::verge` below 0 leaves the skin smooth, as a nail. Above 0 it says that `uv.x` holds the flush (0 to 1) and `uv.y` the signed distance to the nearest fold in metres.
- Skin seen in mirrors and through glass has its plain colour. The studio, OpenGL and Metal renderers ignore the flag.

## Rigid bodies
- `RigidBodies` wraps `rapier3d` behind engine types: a terrain grid, fixed boxes, one walking capsule and dynamic balls or convex hulls. Headless, fixed substeps of 1/120 s, poses are interpolated.
- Bodies start asleep and cost nothing until touched. `advance` reports only bodies that moved.
- Only small, light things are dynamic. Heavy objects stay fixed.
- `Motion::Guided` marks an instance placed by the CPU, `Renderer::guide` moves it or hides it with `None`. Until the first call it stays at its scene transform.
- The lowest bit of the depth value marks pixels of guided instances in motion. The upscaler drops history where such a pixel was in the last frame and is gone now, so nothing trails behind.
- `RigidBodies::surround` sets the height of the water, or none, and the highest speed of a body. `BodyDesc::buoyancy` above 1 floats. `set_floor` gives the world a lowest height, none at first: a body that falls below it stops and sleeps there, so it no longer keeps the physics awake. `is_lost` tells it, `put` brings it back.
- A step is skipped while every body sleeps and neither the walker nor a pusher comes within 5 cm of one. The first step after a pause puts them where they are now, so they do not strike with the way they went meanwhile.
- A body that stays within 2 mm of one place for half a second counts as resting, even if it still rocks there, so its heap can fall asleep. Without this a small standing cylinder rocks for ever. Computing contacts more often than `rapier3d` does also stops the cylinder, but then a heap of 200 bodies never sleeps.
- A held body follows the hand without lag: its velocity includes that of the hand, and it is shown at the pose of this frame.
- `cargo run --release -p thrust-physics --example measure` times a frame at rest, with hands near nothing, with 200 falling and with 200 settled bodies.
- `hold` drives a body to a wanted pose by velocity, so a held thing pushes others and stops at walls. `release` lets it go with a velocity and a spin. `aim` and `nearest` find what to take, `push` moves one of the capsules made by `add_pusher`.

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
