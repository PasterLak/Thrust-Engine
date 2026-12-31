# 033 Direct light

## Goal
A game that does not need traced light gets an ordinary, cheap picture from the same scene, materials and calls. It is one setting, changed at any time.

## Design

### Setting
`Settings::lighting` is `Traced` or `Direct { shadows }`, with `Shadows::{None, Mapped, Traced}`. `Settings::simple()` is the cheap preset: direct light, mapped shadows, no volumetric light, no bounces, a sky renewed 15 times a second, fourfold anisotropy, and smooth edges from the temporal pass alone. Up to fourfold, only surfaces seen at less than 30 degrees are sampled with it. `Settings::uses_rays` says whether any choice needs rays. The names are those of the raster renderer on branch `lightmare`.

If nothing needs rays, no pass casts one, and neither the scene structure nor moving shapes are built or refitted for them. The shaders are the same sources compiled with `THRUST_NO_RAYS`, which leaves no ray query in them.

Rays can be added one effect at a time, and the frame below stays the same:

| Setting | Adds |
|---|---|
| `Shadows::Traced` | sharp sun shadows from one ray a pixel instead of the maps |
| `traced_reflections` | the scene in water and mirrors, and the traced sea bed |

Either one brings back the scene structure. Bounced light costs no rays here, see below.

### Frame
1. `animate` offers every instance in view to the cluster path of `004-rendering.md`. A list of more than 16 clusters is written by the whole group of 64 threads, because a ground of thousands of clusters would otherwise hold up the pass. Below 3 pixels a triangle it offers the coarse shape, below a radius of 0.12 pixels nothing.
2. The shadow pages that are missing or out of date are chosen, and drawn from the clusters that touch them. In rain and snow `casters` does the same for the map of roofs.
3. The clusters of the view go through both culling phases into the visibility buffer.
4. `shade` finds the surface of a pixel, lights it and composes the colour in one pass. It replaces surfaces, lighting, denoising and composition. Normals, albedo and material are stored only when sprites or a debug view need them.

### Coarse shapes
Loading reduces every opaque part of 160 triangles or more to an eighth, but not below 64, on the vertices it already has. In painted parts each corner then moves to the vertex nearby whose colour is closest to the average around it. Otherwise a thin red twig could paint half a bush. The triangles lie behind the whole ones in the index buffer, so ray structures never see them. A mesh of about a thousand triangles or more gets a third shape of a 64th for the distance. Parts with a tested texture stay whole.

### Shadows
- Virtual maps give every pixel shadows of its own size, keep what does not change and use fixed memory (`084-virtual-shadows.md`).
- Casters between the light and a map are pressed onto its near side by the depth clamp of the pipeline. Clamping vertices instead would tilt large triangles.
- A map of 1024 texels looks straight down and replaces the rays that find what stands under a roof in rain and snow. It is drawn every 64 frames, only in such weather.

### Bounced light from the screen
`global_illumination` above 0 adds the pass `bounce`: a sunlit red wall colours the floor beside it, and light in a street reaches into its shadows. `Settings::simple()` leaves it out, `Settings::without_rays` keeps the wish.
- One pixel in four looks along a random line through itself, six depths to each side, near ones closer together, up to 8 m or 0.6 of the height of the picture. The half circle above the surface is cut into 32 sectors of equal weight. What is found covers the sectors it hides, and every newly covered one brings the light that the last frame showed there, from a coarser mip the further it is. A surface counts as 5 % of the distance to the eye thick, and more the further it is from the pixel, which closes the gaps between depths.
- The sectors left open are the share of the sky, so the pass takes the place of the contact occlusion.
- Light of the last frame contains its own bounces, so light bounces on from frame to frame. Places that were outside of the last picture neither cover nor shine.
- 20 frames are averaged, following the surface by its depth. `shade` mixes nine neighbours on the same plane.
- No memory of its own: it writes the light and moments of traced light, which rest in this mode.
- RTX 3060 Ti, 1280 x 720, mean difference from the traced picture without and with it: a red wall on a white floor 9.5 and 4.4 of 255 for 0.33 ms, a village street 8.0 and 7.3 for 0.25 ms. What is left in the street is mostly reflections and windows.
- Only what the picture shows can shine. A wall behind the camera colours nothing, and what comes into view needs some frames.

### The rest of the picture
- Ambient light is the sky seen along the normal, darkened by contact occlusion in screen space, or by the share of open sky that the bounce pass finds.
- Lamps light without shadows.
- Without traced reflections mirrors and water show the sky. The sea bed is the one computed from the depth of the water.
- `volumetric_light` may stay on. It reads the shadow maps, or casts rays with `Shadows::Traced`.

### Cards without rays
Of several devices the engine takes one that can draw, with ray queries or mesh shaders, then a real card before a software driver, then one with rays, then a discrete one.

A card with mesh shaders but without ray queries draws open worlds this way, and `Gpu::without_rays` tries it on any card. `Gpu::without_mesh_shaders` does the same for cards with rays alone, such as the GTX 10 series, where every primary ray is traced. `Renderer::apply` turns the wanted settings into the nearest possible ones (`Settings::without_rays`), and a wish for traced paths is ignored, so a game needs no second set of settings.
- Characters: every one gets its own clusters, on the vertices the skinning writes. Their bounds are three times the resting radius, so a body that leaves its place further than that disappears.
- Glass is sifted: 22 % of its pixels are drawn, others each frame.
- Particles fall on what the camera sees, by depth, and take sunlight from the shadow maps. This also holds for direct light in open worlds on cards with rays.
- Scenes with live meshes or ground patches answer with the error `render.rays`. `thrust-gl` draws them on such cards, and everything on cards without mesh shaders.

The lists of clusters hold as many as the scene can offer, from 131 thousand to one million, 3 to 25 MB. What does not fit is not drawn.

ThrustVillage without rays on an RTX 3060 Ti at 1920 x 1080: 11.8 ms at night, 11.4 ms under the aurora. It was not tried on a card that has none.

## Limits
- Mesh shaders are required. On cards with rays, without mesh shaders, for studio scenes, while paths are traced, in a headset, with panes, and for scenes with skins, live meshes or glass, the renderer uses rays as before.
- Coats, sheen, brushed metal, skin and hair are drawn as plain surfaces.
- Ray structures of still meshes are built at load time, so that rays can be switched on later.
- Trampled grass stands upright, rooms behind windows are dark and drips are not drawn.
- The maps and their lists take 60 MB and stay allocated after their first use.

## Comparison program
`cargo run --release -p thrust-render --example compare -- <count> still|moving [low] [rest] [traced] [file.png] [--validation]` draws a plane with 2000 to 100000 bodies and prints frame, processor and pass times. `low` flies near the ground, `rest` holds the camera still. The same scene can be built on another engine.

## Acceptance
- `cargo run --release -p thrust-render --example bounce` fails when a red wall does not colour the floor or when bounced light leads away from the traced picture, for the wall and for a village street.
- A plane of two triangles below thousands of bodies is lit evenly.
- No ray query in the shaders used without rays, and no validation messages, also when switching at run time.
- The mode is faster than traced light in the same view. Numbers are recorded in the game that uses it.
