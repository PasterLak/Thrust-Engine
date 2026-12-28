# 026 Metal renderer

## Goal
The scenes of the OpenGL renderer run on Macs through Metal, faster than through Apple's frozen OpenGL 4.1, with the same picture and the same memory limits.

## Layers
| Crate | Role |
|---|---|
| `thrust-raster` | Everything both raster renderers share (`027-shared-raster.md`): the CPU side, the order of the passes, the shader formulas and `Renderer<B: Backend>`. No GPU API |
| `thrust-gl`, `thrust-metal` | One `Backend` each: buffers, textures, targets, state, and the shader parts that read textures. `Renderer` is an alias for the shared one with that backend |
| `thrust-platform`, feature `metal` | `MetalSurface`: a `CAMetalLayer` in the view of a window. The rest of Metal is inside `thrust-metal` |

`Backend` is a compile-time parameter, so no call goes through a table. `thrust-metal` compiles to an empty crate outside macOS and iOS. Its Metal types stay inside.

A program picks one: `MetalContext::for_window(window, MetalConfig::default())` or `MetalContext::offscreen(..)`, then `Renderer::new(context, &config)`. All other calls equal `thrust-gl`.

## Frame
- One command buffer: uploads, shadow cascades, the lit pass with sky and water, scaling to the output. The drawable is taken last, in `present`, so the window is held for the shortest time.
- At most two earlier frames are in flight. `begin_frame` waits for the third.
- Buffers written every frame are shared and have one copy per frame in flight. All others are private and change through blits from staging chunks, which are used again when their frame is done. A blit has to be a multiple of 4 bytes, so 16 bit indices are filled up to whole words.
- The depth pass before the lit pass is skipped on Apple GPUs, which hide covered pixels themselves. On Intel and AMD both draws need the same depth to the last bit: the position is `invariant` and the library is compiled with `preserveInvariance`.
- Reversed depth in the lit pass, ordinary depth in the shadows. The lens of the far ground is turned round on the CPU, the near one in the shader like all meshes.
- Metal cannot clear depth inside a pass. Between far ground and scene a triangle over the whole picture writes the farthest depth and no colour.
- Vertices are pulled by index from buffers. Base vertex and base instance replace the attribute offsets of OpenGL.
- On iOS the layer lies above that of the view and is always in step with the screen. BC textures are not used there.
- On Apple GPUs multisampled colour and depth are memoryless. On Intel and AMD they are private textures.

## Shaders
The formulas come from `thrust-raster`. `dialect.metal` gives the GLSL names to Metal types, `*.maps.metal` read the textures, `main.metal` holds the entry points. `source.rs` puts each group of shared functions into a struct, whose members stand for the globals of GLSL. The particles are a library of their own. Both are compiled at start, because the offline compiler is part of Xcode and not of every Mac. Function constants make the variants. `metal_compare` compares the pictures of both renderers.

Two checks work on any computer. `tools/apple.sh` checks the Rust types for macOS. The test `every_library_has_valid_names_and_types` reads the shaders as C++ with clang, found beside the Android NDK or in the path, against the small `tests/metal/metal_stdlib`. It finds unknown names, wrong types and wrong numbers of components, but neither address spaces nor wrong pictures.

## Colour
The layer is marked as sRGB. Without a mark macOS sends the values to the panel as they are, and the wide panels of Macs show them too saturated. OpenGL windows on macOS still do that.

## Painter
`thrust_metal::Painter` has the calls of the OpenGL one (`022-opengl.md`). Letters, clipping and the list of quads are shared in `thrust-raster`, and a `Canvas` per API only keeps the letter texture and draws the list. Letters travel through staging chunks, quads through one buffer per frame in flight. A program uses either the painter or the renderer on a window.

## Without vertical sync
macOS shows at most one picture per refresh and keeps three. A program that draws faster waits in `present` until one is free, so single frames take up to two refreshes longer although neither processor is busy. Use vertical sync outside of measurements.

## Devices
On a Mac with two GPUs, the first window on the strong one takes about 1.4 s, because macOS switches the screen over to it. `low_power` avoids that.

`MetalConfig::low_power` picks the GPU that is built into the processor. BC textures are used where the GPU has them, ETC2 on Apple GPUs without BC, else plain RGBA.

## Cost
MacBook Pro 16 (i7-9750H, Radeon Pro 5300M), 1280x720, desktop quality, 4 samples, means of three runs in turns, because frames differ in cost. `Whole` is the time from the first call to the finished GPU work. The last two columns have `fresh_shadows`.

| Scene | Whole | GPU | Whole, fresh | GPU, fresh |
|---|---:|---:|---:|---:|
| `village` street | 6.2 ms | 4.4 ms | 7.5 ms | 5.3 ms |
| `village` shore | 4.1 ms | 2.5 ms | 4.5 ms | 2.7 ms |
| `village` mist | 6.0 ms | 4.2 ms | 7.6 ms | 5.3 ms |
| `village` night | 7.0 ms | 5.2 ms | 7.4 ms | 5.2 ms |

On the built-in Intel UHD 630 the street takes 16.1 ms of GPU time, 21.1 ms with fresh shadows and 30.3 ms without the depth pass as well.

The Radeon changes its clock with load and heat: the same street took 2.9 ms of GPU time in one session and 5.3 ms in another. Compare two versions only in turns within one run. The OpenGL timer query on macOS can report more than the whole frame takes. With a locked screen macOS gives OpenGL without a window to the built-in GPU, which makes the comparison worthless.

## Lighting effects
They are those of `022-opengl.md`, from the same formulas. `Quality` sets macros in front of the library, so a change of one of them compiles it again.
- Contact shadows need the depth before the lit pass. The pass is split: the first half keeps colour and depth and resolves depth from its first sample, two small passes find and smooth the shadows, the second half goes on. Apple GPUs keep these targets in memory when `Quality::occlusion` or `Quality::motion_blur` is set, else they stay memoryless.
- Depth is reversed here. The shaders turn it round when they read it, so the shared formulas see the values of OpenGL.
- Motion blur, contrast and saturation run in the pass that scales the picture. Without a window they need a picture of their own, made when first used.
- Films are drawn from the top row down, those of OpenGL from the bottom up. `Backend::FILMS_FROM_TOP` tells the boards.
- Own surface shaders: `source.rs` turns `inout Type` and `out Type` into references and leaves out `in`. Each text is a library of its own with two pipelines. Its errors are `metal.shader` with the line of the text.
- Splats and shadows of planet ground use the shared `splat.glsl` and `patch.glsl`.

## Not there
Both eyes of a headset, because macOS has no OpenXR runtime: `aim` returns `raster.eyes`.

## Not tested
Apple GPUs, 120 Hz on iOS, a screen with another refresh rate than 60 Hz, moving a window between screens, baked light. What `thrust-gl` leaves out of a scene is left out here too (`022-opengl.md`). On an Intel UHD 630, OpenGL and Metal differ by up to 7.4 for planets and near ground, because `hash21` rounds differently there.

## Errors
`metal.context`, `metal.shader`, `metal.memory`, `metal.call`, `metal.limit` (a texture format was asked for that the GPU lacks), `metal.picture`, `metal.surface`, and the shared `raster.scene`, `raster.memory`, `raster.limit` and `render.room`.

## Acceptance
Run with `MTL_DEBUG_LAYER=1`, which turns on Metal's own validation.
- `cargo tree -p thrust-metal -e normal` contains neither `glow` nor `ash`.
- `metal_village` renders with both GPUs (`--low-power`) and both qualities (`--phone`) without a problem.
- `metal_compare` finds a mean difference below 1 of 255 to `thrust-gl`, over tiles of 16 pixels. Measured on a Radeon Pro 5300M: 0.00 to 0.75, effects, own shaders and splats 0.11 to 0.26.
- The painters of both APIs differ by at most 1 of 255 in any pixel. Measured: 0. `metal_compare` checks this too.
- `metal_moving` passes the checks of `moving`: memory is constant and frames allocate nothing.
- `metal_embers` draws particles with the checks of `embers`.
- `metal_looks` passes the checks of `lighting`, `splats`, `surfaces` and `screens` (`--lighting` and so on run one).
- `metal_effects` passes the checks of `effects`: each effect changes the picture, 300 frames allocate nothing.
- `metal_worlds` passes the checks of `solar_system`, `landing` and `shifting` (`--planets`, `--landing`, `--shifting` run one).
- `metal_window 3300` runs for a minute with constant memory.

## To run on a Mac
Each line starts with `MTL_DEBUG_LAYER=1 cargo run --release -p thrust-metal --example`. All passed on 2026-12-28 on a MacBook Pro 16 with a Radeon Pro 5300M.

| Example | Shows |
|---|---|
| `metal_village` | Four pictures in `.cache/metal-village`, `errors and debug messages: 0` |
| `metal_embers` | Its checks pass, no heap allocations, 0 messages |
| `metal_effects` | Five lines `no-..: mean difference` of at least 0.05, `heap allocations in 300 frames: 0`, 0 messages |
| `metal_looks` | Each lighting effect changes the picture, walls of splats have the right order and colour, a broken shader is refused, a film equals its camera, 0 messages |
| `metal_worlds` | Sizes of planets within 1.5 pixels, `largest change between two frames` below 6, shifts below 0.15, 0 messages |
| `metal_compare` | Every line below 1.00 of 255. It takes a minute or two. Keep the screen on: with a locked one OpenGL runs on the built-in GPU, whose planets differ |
| `metal_window 3300`, with `--effects` for the lighting effects | A window for a minute, constant memory |
