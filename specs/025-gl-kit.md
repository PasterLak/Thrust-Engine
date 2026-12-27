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

- `Mesh` holds vertices with its own 32-bit indices, never changes after it is made, and is released on its own. It is for worlds that load and unload pieces, such as voxel chunks. `Geometry` stays the choice for shared 16-bit indices.
- `Layers` is a target with up to four color textures and a depth texture that later passes can read, for normals, weighted transparency and ambient occlusion. `Gl::begin_layers` says how many of them the next draws write.
- `Texture::pixelated` turns filtering off for pixel art.
- `Texture::pixels` takes bytes in `Rgba8`, `Rg8` or `R8`, unfiltered and without mip levels. Masks of one or two channels need a quarter or half of the memory.
- `Texture::release` frees a texture. Nothing is freed on drop.
- `Texture::floats` makes a one-channel half-float texture (R16F) from `f32` values, for tables a shader reads.
- `Gl::guest` works inside a program that made the OpenGL context itself, for example a game in another language that gives single passes to the engine. It takes only the loader function. The host shows the picture, `present` is an error, and state is only changed by the calls the guest makes.
- `MeshPool` keeps many meshes with one layout in one vertex and one index buffer, which grow up to a fixed limit. `tighten` moves all pieces into smaller buffers when more than half is unused; the owner calls it with every piece it holds. A draw takes a list of pieces with the number of their instance, so hundreds of meshes are drawn without changing a binding. It uses `ARB_base_instance` where the driver has it and moves the instance attributes for each draw where not. It leaves the program, textures and all fixed state alone and ends with no vertex array bound.

Objects live as long as the context. Only targets, which follow the render scale, programs, which a game may reload, and meshes are released earlier.

Shaders are GLSL 3.30 text, compiled by the driver at start. A broken one is an error with the log of the driver, so a game can keep the old program.

## Errors
`gl.context`, `gl.create`, `gl.shader`, `gl.link`, `gl.layout`, `gl.capacity`, `gl.texture`, `gl.framebuffer`, `gl.error`.

## Acceptance
- A game with terrain, reflecting water and bloom holds 60 frames per second at 1366x768 on Intel HD Graphics 3000 with automatic scale. Measured with Fjord Run on 2026-12-24: 59.5 fps, median 16.8 ms, 99th percentile 17.5 ms, render scale 70 %.
- `cargo tree -p thrust-gl-kit -e normal` contains neither `ash` nor `thrust-gl`.
