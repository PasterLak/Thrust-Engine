# 022 OpenGL renderer

## Goal
The same scene code runs on old PCs and later on phones: a second, simple raster renderer for OpenGL 3.3 and OpenGL ES 3.0, with fixed memory limits and no Vulkan in the program.

## Layers
| Crate | Role |
|---|---|
| `thrust-scene` | `SceneDesc`, `Environment`, `View` and what they contain. Sits between L2 and L3, uses only `thrust-core` and `thrust-asset`. `thrust-render` re-exports all of it |
| `thrust-platform`, feature `gl` | `GlContext`: creates a context for a window or without one, loads functions, presents. It knows no OpenGL calls |
| `thrust-raster` | The CPU side, the order of the passes and the shader formulas. Shared with `thrust-metal` (`027-shared-raster.md`) |
| `thrust-gl` | The OpenGL side (L3). Takes ownership of a `GlContext`. No OpenGL type leaves it |

It is not a backend behind `thrust-gpu`: bindless textures, buffer addresses, compute and ray queries have no counterpart in the baseline. The two renderers share data types and formulas, no code paths. `thrust-gl` may use `thrust-render` only in its examples, to compare pictures.

## Baseline
- One GLSL source. A short header makes it `#version 330 core` or `#version 300 es`.
- No compute, storage buffers, indirect draws or base instance.
- Optional and detected: BC textures, timer queries, debug output, anisotropic filtering, framebuffer invalidation on desktop, shader compile on driver threads.
- All programs are started before the first is asked for its result, on 3 driver threads. More are faster on a first start, but each keeps 20 to 25 MB of driver memory. `change_quality` keeps the programs when no constant in them changes.
- Mesa translates shaders on the calling thread, whatever number of driver threads is asked for. There, `GlContext::helper` gives up to 3 threads a context that shares objects. They build the programs in the order of the list, those of a first picture first, and end when nothing is left. The renderer waits only for a program it draws with: one that nobody has begun is built on the spot. A program that fails is reported when it is used. The last helper hands free memory back to the system. Dropping the renderer waits for the programs in work, because Mesa must not run while the process ends.

## Frame
1. The CPU tests bounding spheres, four at once, against the camera and every shadow cascade, picks `Motion::Detail` levels, and groups what is visible by mesh.
2. Only a list of 32 bit instance numbers is sent per frame. Transforms stay in a texture that the vertex shader reads, changed ones are patched.
3. Shadow cascades are drawn into one depth array, the far ones not in every frame.
4. On desktop a depth pass, then a forward pass with multisampling, tone mapping in the fragment shader into 8 bit colour: no float render target is needed. Then sky, then water, blended.
5. Resolve, scale to the output, present.

A draw is one mesh part with all its visible instances. Parts are sorted by program and material.

## Light
- Sun or moon from `Environment::sky`, cascaded shadows with hardware filtering.
- Sky: single scattering computed on the CPU into a 64 x 64 texture, two rows per frame when the hour changes. Its spherical harmonics light the ambient side.
- `Renderer::set_lamp` and `set_material` change what is loaded. `add_lamp` and `remove_lamp` work without a new scene, in the places of `SceneRoom::lamps`, as in `019-lamps.md`. `paint_board` and `place_board` are those of `024-boards.md`: boards are quads in the scene pass, so edges and what stands before them are smoothed with the samples, and only changed rows are sent.
- Lamps: the 64 nearest in view go into 16 x 9 x 16 view cells. A cell keeps 4 or 8 lamps, nearest first.
- `Quality::roofs`, off by default, is for scenes with rooms. When the scene is loaded, the CPU notes the height of the roof for every 0.75 m of ground, from its still, solid instances below 60 m of radius, without leaves, glass, water and terrain. The shader reads 3 x 3 cells of this map, smoothly weighted. Below a roof light and reflections of the sky give way to what lamps would bounce, and exposure follows the lamps when the eye is there. The map takes 4 bytes per cell, at most 1024 x 1024; a wider scene has none. Instances added later, things that move, poles and what is below 1.8 m are no roofs.
- Fog and tone curve use the formulas of the ray traced renderer. Exposure follows an estimate from sun and sky, because reading the picture back stalls phones.

## What looks different from the ray traced renderer
- No bounced light, unless it is baked (`056-baked-light.md`), and no contact shadows from the sky. Lamps cast shadows and objects are reflected only with the settings of "Effects". Rooms and covered places are too bright by day without `Quality::roofs`, and with it bounced light has no direction and passes walls.
- Clouds are flat and cast no shadow. No puddles, tracks, rain or falling snow. Wet and snowy surfaces are only tinted.
- Water reflects the sky and hides the ground by depth, without refraction. Waves that get smaller than a pixel in the distance fade out, or they would form rings.
- `TERRAIN` and `BLENDED` materials show their own textures without blending, `WINDOW` is dark glass. Studio materials are drawn as plain ones unless `Quality::studio` is set.
- `SceneDesc::profiles` are ignored. `lights` and `lamps` shine: a panel shines as a half sphere from its middle, a spot has no picture. Materials with `LIGHT` glow but light nothing.
- `Blanket` motion and the tables `rooms` and `room_light` are ignored.

## Effects
`Limits::effects` says that a backend has them. `thrust-gl` and `thrust-metal` do. Particles have their own `Limits::particles`.
- Glass: `GLASS` materials are two blended steps after the water, one that tints what is behind and one that adds reflections and lamp light. Nothing is sorted, because both steps give the same result in any order. Flat clear glass does not bend light. Curved or frosted glass shows the surroundings from the probe instead, when there is one.
- Particles: `burst` and `set_particle_kind` as in `thrust-render`. A particle is written once, when it is thrown, and the vertex shader computes its flight. It lands on the still, solid instance below it, taken as a box. Particles glow or take the light of their place.
- `SceneDesc::particle_extras` (`020-particles.md`) works without rays. `traced` draws particles with opacity into the shadow maps of the sun as cards that face it, and all of them into the probe. Mirrors show them anyway. Lamps that cast shadows leave them out. `lamps` are computed on the CPU from 4 particles of each burst, at most 4096 in all, cast no shadows and do not count as indoor light. `trails` keep nothing: the vertex shader computes the flight again for 7 earlier moments. `models` are instances placed by the CPU, so they have light and shadows. They land on the box below them and rest on it at 0.6 of their radius. `embers` draws each of them.
- Decals: `add_decal`, `set_decal` and `remove_decal`. A decal is painted over at most 16 still, solid instances that its box touches, by drawing their triangles again inside its window. Things that move take none.
- `Quality::lamp_shadows`, off by default, is the number of shadow faces with `lamp_shadow_side` texels for the strongest lamps near the eye. A face is drawn again only after something moved in it, at most 4 faces per frame.
- `Quality::reflections`, off by default, is the side of one cube around the head, of which one face is drawn per frame. Reflections are bent towards the distance stored in it, so they fit in rooms but are not exact, and things that move are up to six frames late in them.
- `Quality::mirror_scale`, off by default, draws one flat mirror per frame a second time, at this share of the picture size and only inside its window. Mirrors are flat faces of smooth metal without normal maps, also of meshes, materials and instances added while the scene runs. The one that fills most of the view is chosen, others use the probe. Mirrors show no mirrors.

## Lighting effects
`Quality` compiles a pass in, `Renderer::set_effects(Effects)` sets its strength at any time. A strength of 0 skips the pass, whose textures are made when it first runs, and the default `Effects` give exactly the picture without them. `thrust-metal` has all of them (`026-metal.md`).
- Backdrop: `set_backdrop` and `turn_backdrop` as in `004-rendering.md`. The map of the whole sphere replaces sky, clouds, stars and moon in the picture, reflections, fog and ambient light, and its sun becomes the sun. It works at every quality.
- `Quality::occlusion`: 12 samples within 0.9 m of the depth pass, at half the picture size, smoothed and joined by depth. It darkens indirect light only. Leaves, grass and planet ground cast none.
- `Quality::soft_shadows`: shadows of the sun widen with the distance to what casts them, for a sun of `Effects::sun_radius` radians. 8 texels look for casters, then 16 are compared, over at most 28 texels.
- `Quality::shafts`: that many steps along each view ray through the shadow maps. The air ends with the last cascade.
- `Quality::motion_blur`: that many samples along the way of a pixel since the last frame, for `Effects::motion_blur` of the frame time. It follows the camera, including its turns. An instance that moved in this frame counts as moving with the camera, so what the camera follows stays sharp. Headsets get none.
- Colour: exposure, warmth and tint act on light before the tone curve, contrast and saturation in the last pass on everything but overlays.
- Subsurface scattering: `SKIN` materials wrap light around their edge and let it through from behind, red furthest, by the square root of `Material::scatter` up to 0.02 m. It is a formula, not a blur.

## Studio
`Quality::studio` draws the look of `014-studio.md` without rays: flat sky and ambient light, one key light, pit, haze, beam, portal, outline shells and drifting dots, with a plain gamma curve. It is a constant of the programs and costs other scenes nothing. `Renderer::set_studio` changes the values every frame.
- Veils and the portal are a last, blended step that writes no depth. Their colours are premultiplied: a glow adds, a dot covers.
- `guide` with an unchanged transform sends nothing to the GPU, so still objects may be guided every frame.
- Dots with `Motion::Drift` move in the vertex shader and are never culled, so thousands of them cost the CPU almost nothing. `guide` has no effect on them.
- A `PIT` keeps its normals too. Seen almost along the ground, the normals of its near rim point away from the eye, and turning them around would leave a dark, jagged band.
- Leaves keep the side they face, so those turned away from the light stay dark, and they mirror nothing. Metal mirrors the flat sky, and objects only with the settings of "Effects".
- A key light from straight above needs `shadow_distance` close to what is really seen: half of it sharpens shadows as much as twice the shadow size.
- `Renderer::show_overlay` lays a `Canvas` over the picture at output size, with or without a studio. The Vulkan renderer darkens the picture around it unless its first pixel is fully clear, as in a speed display.

`Quality` is a plain struct. `Quality::desktop()` and `Quality::phone()` fill it: render scale, samples, shadow size, cascades and distance, lamps per cell, normal maps, depth pass, resting shadows, roofs, effects, frame budget, texture side and texture megabytes. `Renderer::change_quality` releases the scene, so the caller loads it again.

## Limits
- Fixed when the scene is loaded: instances, meshes, parts, materials, bones, vertices and indices, from the scene and `SceneRoom`, as in spec 018. Nothing is allocated per frame.
- Textures: all of one size limit, halved until they fit into the texture budget. BC on desktop, ETC2 and EAC on ES 3.0, where they are always present, and plain RGBA if BC is missing. Each format is cooked once and kept in the asset cache. `RendererConfig::coding` asks for one, so a PC can cook what phones need: a release pack holds only the formats that were loaded before `export`.
- 64 lamps per frame. 4 morph targets per actor, the strongest ones.
- `Motion::Guided` follows spec 013: visible at its scene transform until the first `guide`, and `guide` never shows more than `Visibility` allows.
- Surfaces are drawn from both sides, because `SceneDesc` promises no winding.

## Cost
RTX 3060 Ti and i7-12700K, desktop context, 1280x720, medians. This says nothing about phones or old PCs. `village` has 20 000 grass tufts, 600 trees and 12 lamps, of which about 14 000 instances are in view.

| Scene | CPU | GPU | Buffers, textures and targets |
|---|---:|---:|---:|
| `village` street, desktop quality | 0.75 ms | 1.32 ms | 86 MB |
| `village` street, phone quality | 0.56 ms | 0.64 ms | 20 MB |
| 100 actors with 6144 triangles each | 0.13 ms | 0.82 ms | - |
| 8000 instances, 1000 added and removed per frame | 0.39 ms | 1.44 ms | constant |
| `effects`: every effect at once in a small scene | 0.23 ms | 0.40 ms | constant |

`lighting` at 1280x720 on an AMD Renoir laptop chip, runs interleaved, GPU time against the same scene without effects: occlusion 1.26 times, soft shadows 1.17, shafts with 12 steps 1.54, motion blur 1.02, colour within the noise, all at once 2.0.

Shadow maps above 1024 texels a side keep 24 bits. With 16 bits `village` saves 24 MB and no time, and thin shadows of grass change in up to 1 % of the pixels.

Start on the AMD Renoir laptop chip with Mesa, `opening` at 1280x720: first picture after 4.4 s without helpers and 0.3 to 0.6 s with them when the driver cache is empty, 0.24 s and 0.16 s when it is filled. While the rest is built, frames stay at 8 ms on a quiet computer and reach 65 ms on a busy one. An exported game with 132 things: 6.1 s and 0.9 to 1.8 s, its memory after 6 s 278 MB and 204 MB. With a filled cache it keeps 9 MB more than without helpers.

## Painter
The letters and the list of quads live in `thrust-raster`, `GlCanvas` draws them. `thrust-metal` has the same painter.

`Painter` draws the flat interface of ordinary programs, without a scene. It takes a `GlContext` like the renderer.

A game with a scene asks the renderer instead: `renderer.painter(font, quads)` makes a painter in its context, and `renderer.paint(&mut painter)` lays what it holds over the finished picture, once a frame between `render` and `present`. Pictures read with `read_picture` hold it too. Only the quads travel to the GPU, unlike `show_overlay`, which sends a whole picture.

- Coordinates are pixels from the upper left corner. Colours are plain 8 bit values and are not converted.
- Rectangles and letters go into one instance buffer and are drawn in the order of the calls with one draw. Its capacity is fixed, what does not fit is left out and counted by `lost`.
- Letters come from a font file given by the program. They are rasterized when first used and kept in one 1024x1024 coverage texture, 1 MB. A full texture is emptied at the next `begin`; `incomplete` tells the program to draw again.
- `text` cuts a line that is wider than its limit and ends it with an ellipsis. There is no kerning. The size is the height of the first font from its highest to its lowest point, and the letters of all other fonts have the same em. Joined scripts are set by `thrust-text` (`specs/052-scripts.md`), `add_font` adds fonts for letters that the first one lacks.
- `paragraph` breaks lines in a column and aligns them like `Sheet` (`specs/029-sheet.md`). It returns its height, and `measure` gives the same without drawing.
- `picture` draws into memory and also works without a window.

## Phones
Android is described in `040-android.md`. It has run in the emulator, never on a real phone, so real numbers for `Quality::phone` are missing. On macOS the renderer runs on OpenGL 4.1, but `thrust-metal` is faster there. Linux works: `village`, `moving` and `window` pass on an Intel HD Graphics 3000 with Mesa 25.2.8.

With OpenGL ES, `GL_EXT_multisampled_render_to_texture` replaces the multisampled buffers and the resolve, and `GL_EXT_disjoint_timer_query` gives GPU times. `cook_textures` cooks what a list of materials needs without a GPU, for release packs.

## Errors
`gl.context`, `gl.shader`, `gl.limit` (the device is below the baseline), `gl.memory`, the shared `raster.scene`, `raster.memory` and `raster.limit`, and `render.room` as in spec 018.

## Acceptance
- `cargo tree -p thrust-gl -e normal` contains neither `ash` nor `thrust-gpu` nor `thrust-shader`.
- `village` renders without a window with both contexts (`--es`, `--phone`, `--etc2`, `--plain`) and reports no OpenGL errors.
- `compare` finds a mean difference below 28 of 255 to `thrust-render`, over tiles of 16 pixels. Measured: 18 to 22.
- Every shader variant passes `glslangValidator` for both languages. It is looked for in `VULKAN_SDK` and `PATH`. Without it the test is skipped, but with `CI` set it fails, except on Windows.
- `Painter`: unit tests for letters and ellipsis, `picture` returns the drawn colours without a window.
- `effects`: turning off each effect changes the picture, and 300 frames with all of them allocate nothing.
- `lighting`: each lighting effect changes the picture, compiled in but off changes no pixel, and 200 frames with all of them allocate nothing. `--measure` times each of them.
- `moving`: a pose on the GPU equals the CPU, an actor that was posed far away and moved back stays visible, a spawned scene equals a loaded one, memory is constant and frames allocate nothing.
- `opening`: with an empty driver cache the first picture comes before all programs are built, changing the quality while programs are built and dropping a new renderer at once report no OpenGL errors.
