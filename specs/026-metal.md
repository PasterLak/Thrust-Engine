# 026 Metal renderer

## Goal
The scenes of the OpenGL renderer run on Macs through Metal, faster than through Apple's frozen OpenGL 4.1, with the same picture and the same memory limits.

## Layers
| Crate | Role |
|---|---|
| `thrust-raster` | Everything both raster renderers share on the CPU: culling, instance lists, cascades, lamps, sky, meshes, materials, actors and `Renderer<B: Backend>`. No GPU API |
| `thrust-gl`, `thrust-metal` | One `Backend` each: buffers, textures, targets, shaders and the passes of a frame. `Renderer` is an alias for the shared one with that backend |
| `thrust-platform`, feature `metal` | `MetalSurface`: a `CAMetalLayer` in the view of a window. The rest of Metal is inside `thrust-metal` |

`Backend` is a compile-time parameter, so no call goes through a table. `thrust-metal` compiles to an empty crate outside macOS. Its Metal types stay inside.

A program picks one: `MetalContext::for_window(window, MetalConfig::default())` or `MetalContext::offscreen(..)`, then `Renderer::new(context, &config)`. All other calls equal `thrust-gl`.

## Frame
- One command buffer: uploads, shadow cascades, the lit pass with sky and water, scaling to the output. The drawable is taken last, in `present`, so the window is held for the shortest time.
- At most two earlier frames are in flight. `begin_frame` waits for the third.
- Buffers written every frame are shared and have one copy per frame in flight. All others are private and change through blits from staging chunks, which are used again when their frame is done. A blit has to be a multiple of 4 bytes, so 16 bit indices are filled up to whole words.
- On Intel and AMD the solid meshes without cutouts are first drawn into the depth buffer only, so that each pixel is shaded about once. Apple GPUs do that by themselves and skip it. Both draws need the same depth to the last bit: the position is `invariant` and the library is compiled with `preserveInvariance`.
- Reversed depth in the lit pass, ordinary depth in the shadows.
- Vertices are pulled by index from buffers. Base vertex and base instance replace the attribute offsets of OpenGL.
- On Apple GPUs multisampled colour and depth are memoryless. On Intel and AMD they are private textures.

## Shaders
`shaders/*.metal` are joined into one library and compiled at start, because the offline compiler is part of Xcode and not of every Mac. Function constants make the variants. The formulas repeat the GLSL ones, and `metal_compare` keeps both alike: change both.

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
MacBook Pro 16 (i7-9750H, Radeon Pro 5300M), 1280x720, desktop quality, 4 samples, medians. `whole` is the time from the first call to the finished GPU work. The OpenGL timer query on macOS can report more than the whole frame takes.

| Scene | Whole | CPU | GPU | GPU without the depth pass |
|---|---:|---:|---:|---:|
| `village` street | 3.8 ms | 0.7 ms | 2.9 ms | 3.7 ms |
| `village` shore | 2.7 ms | 0.6 ms | 1.8 ms | 2.0 ms |
| `village` mist | 4.4 ms | 0.7 ms | 3.5 ms | 4.2 ms |
| `village` night | 4.1 ms | 0.7 ms | 3.2 ms | 4.3 ms |
| 100 actors with 6144 triangles each | 3.0 ms | 0.1 ms | 2.7 ms | - |
| 8000 instances, 1000 added and removed per frame | 4.9 ms | 0.3 ms | 4.5 ms | - |

On the built-in Intel UHD 630 the street takes 21.1 ms of GPU time, 30.3 ms without the depth pass, and the shore 7.8 ms either way.

These are times of a cool machine. When it is hot or busy they double, so compare two versions only in turns within one run. Before the depth pass Metal needed 13 to 30 % less whole time than OpenGL in such a run. With a locked screen macOS gives OpenGL without a window to the built-in GPU, which makes the comparison worthless.

## Not tested
Apple GPUs, a screen with another refresh rate than 60 Hz, moving a window between screens. What `thrust-gl` leaves out of a scene is left out here too (`022-opengl.md`).

## Errors
`metal.context`, `metal.shader`, `metal.memory`, `metal.call`, `metal.limit` (a texture format was asked for that the GPU lacks), `metal.picture`, `metal.surface`, and the shared `raster.scene`, `raster.memory`, `raster.limit` and `render.room`.

## Acceptance
Run with `MTL_DEBUG_LAYER=1`, which turns on Metal's own validation.
- `cargo tree -p thrust-metal -e normal` contains neither `glow` nor `ash`.
- `metal_village` renders with both GPUs (`--low-power`) and both qualities (`--phone`) without a problem.
- `metal_compare` finds a mean difference below 1 of 255 to `thrust-gl`, over tiles of 16 pixels. Measured: 0.3 to 0.5.
- The painters of both APIs differ by at most 1 of 255 in any pixel. Measured: 0. `metal_compare` checks this too.
- `metal_moving` passes the checks of `moving`: memory is constant and frames allocate nothing.
- `metal_window 3300` runs for a minute with constant memory.
