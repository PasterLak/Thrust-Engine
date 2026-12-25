# 025 OpenGL kit

## Goal
Building blocks for games that draw their own look on old PCs, such as laptops from 2011 with OpenGL 3.3. `thrust-gl` (spec 022) takes a scene and decides how it looks. The kit takes shaders and buffers of the game and decides nothing.

## Design
`thrust-gl-kit` (L3) knows `thrust-core` and the `GlContext` of `thrust-platform`. It shares no code with `thrust-gl` and no OpenGL type leaves it. It needs a window and desktop OpenGL 3.3.

- `Gl` takes ownership of a `GlContext`. All state is set by `Program::bind` with a `Raster` value, so no draw depends on what ran before it.
- `Geometry`, `Instances` and `UniformBuffer` hold plain `Pod` data. A `Layout` is checked against the size of the type when a buffer is created. Instance buffers have a fixed capacity and are renewed on every write, so the CPU never waits for the GPU.
- Color targets are `R11F_G11F_B10F`, half the size of RGBA16F.
- `Post` is one chain: bloom in five levels, light shafts at quarter size, exposure and tone mapping at the render size. The last pass smooths edges on finished colors and scales them to the window, because stretching HDR values leaves blocky edges around lights.
- `Overlay` draws lines, bars and text at window resolution. Letters are strokes, so there is no font file.
- `GpuTimer` reads frame times five frames late, without stalls. `ScaleController` from `thrust-core` turns them into a render scale. After each step down it waits longer before it tries a step up, so the scale does not swing.

Objects live as long as the context. Only targets, which follow the render scale, and programs, which a game may reload, are released earlier.

Shaders are GLSL 3.30 text, compiled by the driver at start. A broken one is an error with the log of the driver, so a game can keep the old program.

## Errors
`gl.context`, `gl.create`, `gl.shader`, `gl.link`, `gl.layout`, `gl.capacity`, `gl.texture`, `gl.framebuffer`, `gl.error`.

## Acceptance
- A game with terrain, reflecting water and bloom holds 60 frames per second at 1366x768 on Intel HD Graphics 3000 with automatic scale. Measured with Fjord Run on 2026-12-24: 59.5 fps, median 16.8 ms, 99th percentile 17.5 ms, render scale 70 %.
- `cargo tree -p thrust-gl-kit -e normal` contains neither `ash` nor `thrust-gl`.
