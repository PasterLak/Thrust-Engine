# 027 Shared raster renderer

## Goal
A feature of the raster renderers is written once, in `thrust-raster`, and works in `thrust-gl` and `thrust-metal`. A backend holds only what its API forces it to.

## What lives where
| Part | Place |
|---|---|
| Culling, lists, cascades, lamps, sky, materials, actors, render scale | `thrust-raster/src` |
| Order of the passes and changes of state (`passes.rs`) | `thrust-raster/src` |
| Formulas: vertices, light, surfaces, water, sky, scaling | `thrust-raster/shaders` |
| Buffers, textures, targets, state, texture reads, entry points | the backend |

`thrust-render` is not part of this: it traces rays, its shaders are Slang and need bindless buffers.

## Shader language
`shaders/*.glsl` are GLSL that is also valid Metal inside a struct:
- Blocks are written `BLOCK(Name) { .. } NAMED(name);`, a `vec3` in them is `PACKED`. Their fields are read as `frame.x`, `surface.x`, `lamps.x`.
- Textures are read only through functions of the backend: `albedoTexel`, `armTexel`, `normalTexel`, `skyTexel`, `shadowTexel`, `lampShadowTexel`, `probeTexel`, `mirrorTexel`, `shelterTexel`, `overlayTexel`, `cellTexel`, `sourceTexel`, `instanceTexel`, `boneTexel`, `morphTexel`. They hide that the vertical axis differs. `pixel` counts from the lower left corner.
- Variants are the constants `SKINNED`, `CUTOUT`, `NORMAL_MAP`, `LAYERED`, `CASCADES`, `SHADOW_TAPS`, `LAMP_LAYERS`, `LAMP_SHADOWS`, `REFLECTIONS`, `MIRRORS`, `STUDIO`, `VEIL`, used with `if`, not `#ifdef`.
- No `inout` or `out`, no struct constructors, no `const` globals, `ramp` for `smoothstep`, `saturate` for a clamp to 0 and 1. A `PACKED` field goes into a `vec3` before it is changed.

## Material layers
`Material::coat`, `sheen` and `brushed` look like in `thrust-render` (`004-rendering.md`), with the same formulas in `layers.glsl`. A material has one of them, sheen before coat before brushed. Leaves, water, windows, glass and skin take none, and snow hides them. Reflections are those of the sky and of the plain ground, 6 samples across the grooves. Lamps give no highlights, as on every other surface here.
They are a shader variant (`Look::layered`), so scenes without them pay nothing. As a branch in the common shader they cost 1.7 % of the GPU time on Intel UHD 630.

## Own surface shaders
A game gives a surface its own look without a change of the engine. A `SurfaceShader` is a name and a text with `void dressSurface(inout Dress dress)`. `Renderer::add_surface_shader` takes it here, `Renderer::with_surfaces` in `thrust-render`, `Renderer::dress` puts it on a material with eight numbers, `surface.values[0]` and `[1]`.
- `Dress` (`dress.glsl`) brings place, view, uv, time and distance. The shader changes normal, colour, glow, roughness, metal and shade. The engine keeps light, shadows, reflections, wetness, snow and fog.
- `valueNoise`, `fbm`, `hash21` and `ramp` are there. `place` runs on through a moved origin and repeats after 32 km.
- A text that does not compile returns `gl.shader` or `metal.shader` with its own line number, and the renderer goes on.
- At most 32. Each is compiled at once, with and without a skeleton, so add them while loading. They outlive `load_scene`, `dress` does not.
- One text serves OpenGL, Metal and `thrust-render`. It is written in GLSL. `own.slang` gives Slang the same names: `vec3`, `mix`, `fract`, `mod`, `atan`, `inversesqrt`. Leave out matrices, constants outside of functions, arrays, `texture`, `dFdx` and `discard`.
- `thrust-render` compiles all texts into every shader that meets a surface, so an own look also shows in reflections and its glow lights the scene. They are therefore given when the renderer is made. A pack holds the compiled code and refuses other texts. Renderers without own shaders keep their old code.
- `cargo run --release -p thrust-gl --example surfaces`: seven looks on eight materials cost 0.07 ms at 1280x720 on an RTX 3060 Ti, and taking them off gives exactly the first picture back. `cargo run --release -p thrust-render --example dressed` shows the same looks with ray tracing for 0.4 ms and compares them with the path tracer.

## One interface for all renderers
Meshes, materials, instances, lamps and decals have number types of their own (`MeshId`, `MaterialId`, `InstanceId`, `LampId`, `DecalId`), so a lamp cannot stand where a mesh belongs. `SceneHost` of `thrust-scene` holds what a program does to a scene: load, add, change, guide and remove, sky, ground, origin, boards. `thrust_raster::Renderer` is one, and `thrust_render::Renderer::host(&mut gpu)` gives one for traced light. `thrust-world` shows an ECS through it (`083-world.md`). It works as `dyn SceneHost`, called per change and never per vertex.
- Drawing a frame is not part of it, because a traced frame returns `Commands` that the program completes. What only one renderer has stays on that renderer.
- A new method that both renderers have belongs into the trait, in the same words.
- `cargo run --release -p thrust-gl --example hosted -- --validation` sets up, changes and clears a scene in OpenGL and Vulkan with the same functions, and checks both pictures.

## Adding a feature
1. A formula: change the shared shader. A new file goes into `shaders.rs` and into the lists in `programs.rs` and `pipelines.rs`.
2. A pass over the scene: a new `Step` in `passes.rs`. Each backend says in `set_step` and `of` which state and shaders it uses.
3. A costly part that few materials use: a flag in `Look`, which numbers the variants for both backends, and a constant in both dialects.
4. A setting: a field of `Quality`, read in `thrust-raster`.

## Passes
`Renderer::render` calls the backend in this order: `begin_drawing`, for each shadow cascade that is due `begin_target`, `set_step`, draws, `end_target`, then the scene with the steps `Early`, `Solid`, `Paint`, `Sky`, `Water`, `Veil`, `Tint`, `Glass`, `Particles`, then `end_drawing`. With the effects of `022-opengl.md` the shadow faces of lamps come after the cascades, and one face of the probe and the mirror of each eye are drawn like the scene before it, each with its own `begin_drawing`. A picture that is not an eye keeps light as `sqrt(x / (1 + x))` of the exposed colour in 8 bits, and the probe keeps the distance in alpha.
- `Early` draws solid meshes without cutouts into the depth buffer only, so that each pixel is shaded about once. `Quality::early_depth` turns it off, `Limits::hides_covered` skips it on tiled GPUs. Cutouts gave no gain there. Materials with `MaterialFlags::GRASS` are left out too: thin blades cost more as vertices than they save as pixels.
- Shadow cascades after the first are drawn every second, fourth and eighth frame, never two of them in one frame. They cover 8 % more than they need. As soon as a part of the view leaves the kept cascade, it is drawn at once. Things that move or appear far away therefore get their shadow up to seven frames late. `Quality::fresh_shadows` draws all of them every frame.

Both backends have decals, glass, lamp shadows, reflections, mirrors, roofs, the studio, boards, the overlay, planets and ground. `026-metal.md` lists what only `thrust-gl` has.

## Render scale
`Quality::frame_budget` is the GPU time in milliseconds a frame may take, 0 turns it off. Above it the render scale falls in steps of a tenth to at least half of `render_scale`, and rises again when there is room. A step makes new targets. `FrameStats::render_scale` tells the scale in use. OpenGL on macOS ignores the budget, because its timer reports more than a frame takes. The controller is `thrust_core::ScaleController`, which `thrust-gl-kit` uses too.

It lowers only the cost of pixels. A scene that is limited by its vertices needs a shorter `shadow_distance` or fewer cascades.

A scale up to 2 draws more pixels than the output has, for a picture that is bent afterwards.

## Panini lens
`Effects::panini` from 0 to 1 is the lens of `028-panes.md` for every raster renderer. `View::vertical_fov` holds for the middle column, `Panini::vertical_fov(horizontal_fov, size)` finds it for an angle across.
- Triangles keep straight edges, so the scene is drawn with a flat eye that is wide enough for the edges, and `finish.glsl` takes each pixel from its exact place there. Culling, shadows, mirrors and motion blur know only the flat eye.
- The middle is enlarged, 1.5 times at 120 degrees and strength 1. `Quality::render_scale` of 1.5 makes it sharp again at 2.25 times the pixels. It is not raised by itself.
- Above about 160 degrees `render` returns `raster.panini`. Headsets ignore the setting. `Painter` and the overlay stay straight.
- `Renderer::place` tells where a point of the world is in the picture, `Renderer::ray` what lies under a place.
- RTX 3060 Ti, OpenGL, 1280x720: the difference to perspective is below the noise between two runs of perspective (0.34 to 0.38 ms).

## Acceptance
- `gl_panini` and `metal_panini`: a ball near the edge is round and where `Renderer::place` expects it, perspective is the same afterwards, no heap allocation. `tools/web-compare.sh` compares the lens in WebGPU and WebGL 2.
- `metal_compare`: mean difference below 1 of 255 between both renderers, also for balls with material layers, which must differ from plain ones, and for effects, boards, the overlay, roofs, the studio, planets and ground.
- `every_shader_is_valid_for_desktop_and_embedded` passes with `glslangValidator`.
- `far_cascades_rest_until_the_view_leaves_them`, and the tests of `ScaleController`.
- `moving`, `metal_moving`, `effects` and `metal_effects`: no heap allocation in 300 frames.
