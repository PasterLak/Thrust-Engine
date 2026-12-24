# 015 Raster fallback

## Goal
Let games run on machines without a Vulkan ray tracing GPU, such as laptops from 2011 with OpenGL 3.3. It is a second, much smaller renderer toolkit, not a second back end of `thrust-render`.

## Design
`thrust-gl` (L3) is the only crate that touches OpenGL. It depends on `thrust-core` alone and takes any window with raw handles, so `thrust-platform` and `thrust-gl` do not know each other. `thrust-gpu` stays the only crate with Vulkan.

- `Gl` opens an OpenGL 3.3 core context through EGL, or WGL on Windows, and keeps a copy of the window alive. All state is set by `Program::bind` with a `Raster` value, so no draw depends on what ran before it.
- `Geometry`, `Instances` and `UniformBuffer` hold plain `Pod` data. A `Layout` is checked against the size of the type when a buffer is created. Instance buffers have a fixed capacity and are renewed on every write, so the CPU never waits for the GPU.
- `Texture` and `Target`. Color targets are `R11F_G11F_B10F`, half the size of RGBA16F.
- `Post` is one chain: threshold and bloom in five levels, light shafts at quarter size, then exposure and tone mapping at the render size. The last pass smooths edges on these finished colors and scales them to the window, because stretching HDR values leaves blocky edges around lights.
- `Overlay` draws lines, bars and text at window resolution. Letters are strokes, so there is no font file.
- `GpuTimer` reads frame times five frames late, without stalls. `ScaleController` turns them into a render scale. After each step down it waits longer before it tries a step up, so the scale does not swing.

Objects live as long as the context. Only targets are released earlier, because they follow the render scale.

Shaders are GLSL 3.30 text, compiled by the driver at start. Slang does not produce this version.

## Acceptance
- A game with terrain, reflecting water and bloom runs at 60 frames per second at 1366x768 on Intel HD Graphics 3000 with automatic scale.
- No heap allocation per frame in `thrust-gl` while the render scale is steady.
