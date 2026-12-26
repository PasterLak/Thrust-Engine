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

Either one brings back the scene structure. Bounced light needs the denoiser and stays with `Lighting::Traced`.

### Frame
1. `animate` offers every instance in view to the cluster path of `004-rendering.md`. A list of more than 16 clusters is written by the whole group of 64 threads, because a ground of thousands of clusters would otherwise hold up the pass. Below 3 pixels a triangle it offers the coarse shape, below a radius of 0.12 pixels nothing.
2. `casters` finds the instances every due shadow map needs, then sorts their clusters into one opaque and one tested list a map. It leaves out what is smaller than a texel, what an inner map already covers, and what neither stands in the view nor can throw a shadow into it.
3. One depth-only pass per map draws them.
4. The clusters of the view go through both culling phases into the visibility buffer.
5. `shade` finds the surface of a pixel, lights it and composes the colour in one pass. It replaces surfaces, lighting, denoising and composition. Normals, albedo and material are stored only when sprites or a debug view need them.

### Coarse shapes
Loading reduces every opaque part of 160 triangles or more to an eighth, but not below 64, on the vertices it already has. In painted parts each corner then moves to the vertex nearby whose colour is closest to the average around it. Otherwise a thin red twig could paint half a bush. The triangles lie behind the whole ones in the index buffer, so ray structures never see them. A mesh of about a thousand triangles or more gets a third shape of a 64th for the distance. Parts with a tested texture stay whole.

### Shadows
- Three maps of 2048 texels cover the view between the two distances of `Renderer::shadow_range`. The slices are 70 % logarithmic. A camera high above the ground should pass the distance to the nearest ground, otherwise the first map is wasted on air.
- A map is a square around the sphere of its slice, in steps of whole texels, so it does not crawl when the camera moves or turns.
- The maps are drawn at most 120, 60 and 30 times a second, the second only in every second frame and the third in every fourth. Frames without a due map skip the casters too. All are drawn when a frame takes over 20 ms, and a map is drawn at once when its centre moved by 4 % of its radius.
- Casters between the light and the map are pressed onto its near side by the depth clamp of the pipeline. Clamping vertices instead would tilt large triangles.
- A fourth map looks straight down and replaces the rays that find what stands under a roof in rain and snow. It is drawn every 64 frames, only in such weather.

### The rest of the picture
- Ambient light is the sky seen along the normal, darkened by contact occlusion in screen space.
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
- The maps and their lists take 58 MB and stay allocated after their first use.

## Comparison program
`cargo run --release -p thrust-render --example compare -- <count> still|moving [traced] [file.png] [--validation]` draws a plane with 2000 to 100000 bodies and prints frame, processor and pass times. The same scene can be built on another engine.

## Acceptance
- A plane of two triangles below thousands of bodies is lit evenly.
- No ray query in the shaders used without rays, and no validation messages, also when switching at run time.
- The mode is faster than traced light in the same view. Numbers are recorded in the game that uses it.
