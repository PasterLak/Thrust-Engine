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
- No `inout`, no struct constructors, no `const` globals, `ramp` for `smoothstep`, `saturate` for a clamp to 0 and 1. A `PACKED` field goes into a `vec3` before it is changed.

## Material layers
`Material::coat`, `sheen` and `brushed` look like in `thrust-render` (`004-rendering.md`), with the same formulas in `layers.glsl`. A material has one of them, sheen before coat before brushed. Leaves, water, windows, glass and skin take none, and snow hides them. Reflections are those of the sky and of the plain ground, 6 samples across the grooves. Lamps give no highlights, as on every other surface here.
They are a shader variant (`Look::layered`), so scenes without them pay nothing. As a branch in the common shader they cost 1.7 % of the GPU time on Intel UHD 630.

## Adding a feature
1. A formula: change the shared shader. A new file goes into `shaders.rs` and into the lists in `programs.rs` and `pipelines.rs`.
2. A pass over the scene: a new `Step` in `passes.rs`. Each backend says in `set_step` and `of` which state and shaders it uses.
3. A costly part that few materials use: a flag in `Look`, which numbers the variants for both backends, and a constant in both dialects.
4. A setting: a field of `Quality`, read in `thrust-raster`.

## Passes
`Renderer::render` calls the backend in this order: `begin_drawing`, for each shadow cascade that is due `begin_target`, `set_step`, draws, `end_target`, then the scene with the steps `Early`, `Solid`, `Paint`, `Sky`, `Water`, `Veil`, `Tint`, `Glass`, `Particles`, then `end_drawing`. With the effects of `022-opengl.md` the shadow faces of lamps come after the cascades, and one face of the probe and the mirror of each eye are drawn like the scene before it, each with its own `begin_drawing`. A picture that is not an eye keeps light as `sqrt(x / (1 + x))` of the exposed colour in 8 bits, and the probe keeps the distance in alpha.
- `Early` draws solid meshes without cutouts into the depth buffer only, so that each pixel is shaded about once. `Quality::early_depth` turns it off, `Limits::hides_covered` skips it on tiled GPUs. Cutouts gave no gain there.
- Shadow cascades after the first are drawn every second, fourth and eighth frame, never two of them in one frame. They cover 8 % more than they need. As soon as a part of the view leaves the kept cascade, it is drawn at once. Things that move or appear far away therefore get their shadow up to seven frames late. `Quality::fresh_shadows` draws all of them every frame.

Both backends have the effects, the studio, the roofs, boards and the overlay. Only `thrust-gl` draws both eyes of a headset.

## Render scale
`Quality::frame_budget` is the GPU time in milliseconds a frame may take, 0 turns it off. Above it the render scale falls in steps of a tenth to at least half of `render_scale`, and rises again when there is room. A step makes new targets. `FrameStats::render_scale` tells the scale in use. OpenGL on macOS ignores the budget, because its timer reports more than a frame takes. The controller is `thrust_core::ScaleController`, which `thrust-gl-kit` uses too.

It lowers only the cost of pixels. A scene that is limited by its vertices needs a shorter `shadow_distance` or fewer cascades.

## Acceptance
- `metal_compare`: mean difference below 1 of 255 between both renderers, also for balls with material layers, which must differ from plain ones, and for the effects, boards, the overlay, roofs and the studio.
- `every_shader_is_valid_for_desktop_and_embedded` passes with `glslangValidator`.
- `far_cascades_rest_until_the_view_leaves_them`, and the tests of `ScaleController`.
- `metal_worlds` ends without a problem: sizes of planets, landing, shifts of the origin.
- `moving`, `metal_moving`, `effects` and `metal_effects`: no heap allocation in 300 frames.
