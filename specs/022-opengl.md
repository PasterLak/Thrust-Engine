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
- Optional and detected: BC textures, timer queries, debug output, anisotropic filtering, framebuffer invalidation on desktop.

## Frame
1. The CPU tests bounding spheres against the camera and every shadow cascade, picks `Motion::Detail` levels, and groups what is visible by mesh.
2. Only a list of 32 bit instance numbers is sent per frame. Transforms stay in a texture that the vertex shader reads, changed ones are patched.
3. Shadow cascades are drawn into one depth array, the far ones not in every frame.
4. On desktop a depth pass, then a forward pass with multisampling, tone mapping in the fragment shader into 8 bit colour: no float render target is needed. Then sky, then water, blended.
5. Resolve, scale to the output, present.

A draw is one mesh part with all its visible instances. Parts are sorted by program and material.

## Light
- Sun or moon from `Environment::sky`, cascaded shadows with hardware filtering.
- Sky: single scattering computed on the CPU into a 64 x 64 texture, two rows per frame when the hour changes. Its spherical harmonics light the ambient side.
- `Renderer::set_lamp` and `set_material` change what is loaded. `paint_board` and `place_board` are those of `024-boards.md`: boards are quads in the scene pass, so edges and what stands before them are smoothed with the samples, and only changed rows are sent. `thrust-metal` does not draw them yet.
- Lamps: the 64 nearest in view go into 16 x 9 x 16 view cells. A cell keeps 4 or 8 lamps, nearest first.
- `Quality::roofs`, off by default, is for scenes with rooms. When the scene is loaded, the CPU notes the height of the roof for every 0.75 m of ground, from its still, solid instances below 60 m of radius, without leaves, glass, water and terrain. The shader reads 3 x 3 cells of this map, smoothly weighted. Below a roof light and reflections of the sky give way to what lamps would bounce, and exposure follows the lamps when the eye is there. The map takes 4 bytes per cell, at most 1024 x 1024; a wider scene has none. Instances added later, things that move, poles and what is below 1.8 m are no roofs. `thrust-metal` ignores it.
- Fog and tone curve use the formulas of the ray traced renderer. Exposure follows an estimate from sun and sky, because reading the picture back stalls phones.

## What looks different from the ray traced renderer
- No bounced light, reflections of objects, contact shadows from the sky or lamp shadows. Rooms and covered places are too bright by day without `Quality::roofs`, and with it bounced light has no direction and passes walls.
- Clouds are flat and cast no shadow. No volumetric fog, particles, puddles, tracks, rain or falling snow. Wet and snowy surfaces are only tinted.
- Water reflects the sky and hides the ground by depth, without refraction. Waves that get smaller than a pixel in the distance fade out, or they would form rings.
- `TERRAIN` and `BLENDED` materials show their own textures without blending, `WINDOW` is dark glass. Studio materials are drawn as plain ones unless `Quality::studio` is set.
- `SceneDesc::profiles`, `decals` and `particles` are ignored. `lights` and `lamps` shine, without shadows: a panel shines as a half sphere from its middle, a spot has no picture. Materials with `LIGHT` glow but light nothing. `GLASS` materials are drawn solid.
- `Blanket` motion and the tables `rooms` and `room_light` are ignored.

## Studio
`Quality::studio` draws the look of `014-studio.md` without rays: flat sky and ambient light, one key light, pit, haze, beam, portal, outline shells and drifting dots, with a plain gamma curve. It is a constant of the programs and costs other scenes nothing. `Renderer::set_studio` changes the values every frame.
- Veils and the portal are a last, blended step that writes no depth. Their colours are premultiplied: a glow adds, a dot covers.
- `guide` with an unchanged transform sends nothing to the GPU, so still objects may be guided every frame.
- Dots with `Motion::Drift` move in the vertex shader and are never culled, so thousands of them cost the CPU almost nothing. `guide` has no effect on them.
- A `PIT` keeps its normals too. Seen almost along the ground, the normals of its near rim point away from the eye, and turning them around would leave a dark, jagged band.
- Leaves keep the side they face, so those turned away from the light stay dark, and they mirror nothing. Metal mirrors the flat sky, never objects.
- A key light from straight above needs `shadow_distance` close to what is really seen: half of it sharpens shadows as much as twice the shadow size.
- `Renderer::show_overlay` lays a `Canvas` over the picture at output size, with or without a studio.

`Quality` is a plain struct. `Quality::desktop()` and `Quality::phone()` fill it: render scale, samples, shadow size, cascades and distance, lamps per cell, normal maps, depth pass, resting shadows, roofs, frame budget, texture side and texture megabytes. `Renderer::change_quality` releases the scene, so the caller loads it again.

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

## Painter
The letters and the list of quads live in `thrust-raster`, `GlCanvas` draws them. `thrust-metal` has the same painter.

`Painter` draws the flat interface of ordinary programs, without a scene. It takes a `GlContext` like the renderer, and a program uses one or the other.

- Coordinates are pixels from the upper left corner. Colours are plain 8 bit values and are not converted.
- Rectangles and letters go into one instance buffer and are drawn in the order of the calls with one draw. Its capacity is fixed, what does not fit is left out and counted by `lost`.
- Letters come from a font file given by the program. They are rasterized when first used and kept in one 1024x1024 coverage texture, 1 MB. A full texture is emptied at the next `begin`; `incomplete` tells the program to draw again.
- `text` cuts a line that is wider than its limit and ends it with an ellipsis. There is no kerning, no shaping and one font: scripts it lacks show its box for missing letters.
- `picture` draws into memory and also works without a window.

## Phones
Nothing has run on a phone yet. On macOS the renderer runs on OpenGL 4.1, but `thrust-metal` is faster there. Linux works: `village`, `moving` and `window` pass on an Intel HD Graphics 3000 with Mesa 25.2.8. Missing for `aarch64-linux-android`:
- The Rust target, and `CC` and the linker pointed at an NDK: `meshopt` and `zstd` build C and C++.
- `winit` needs its feature `android-native-activity` or `android-game-activity`, and `thrust_platform::run` needs the `AndroidApp` of the program.
- The window surface dies when the program goes to the background. `GlContext` has to drop and create it again.
- Touch input, asset files from the package, and real numbers for `Quality::phone`.

## Errors
`gl.context`, `gl.shader`, `gl.limit` (the device is below the baseline), `gl.memory`, the shared `raster.scene`, `raster.memory` and `raster.limit`, and `render.room` as in spec 018.

## Acceptance
- `cargo tree -p thrust-gl -e normal` contains neither `ash` nor `thrust-gpu` nor `thrust-shader`.
- `village` renders without a window with both contexts (`--es`, `--phone`, `--etc2`, `--plain`) and reports no OpenGL errors.
- `compare` finds a mean difference below 28 of 255 to `thrust-render`, over tiles of 16 pixels. Measured: 17 to 20.
- Every shader variant passes `glslangValidator` for both languages.
- `Painter`: unit tests for letters and ellipsis, `picture` returns the drawn colours without a window.
- `moving`: a pose on the GPU equals the CPU, an actor that was posed far away and moved back stays visible, a spawned scene equals a loaded one, memory is constant and frames allocate nothing.
