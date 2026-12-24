# 030 Ray traced renderer on Metal

## Goal
`thrust-render` runs on Apple devices with the same picture, the same shaders and no change for its callers.

## Design
`thrust-gpu` has two implementations of one interface. `vulkan/` is built everywhere except on macOS and iOS, `metal/` only there. They are chosen by the target, so no call goes through a table. `types.rs`, `pool.rs`, `scope.rs` and `ranges.rs` are shared. A backend gives the pool and the scopes about ten small functions (`shapes.rs`).

| Vulkan | Metal |
|---|---|
| Global descriptor set | One argument buffer: 2048 textures, 2048 writable textures, 6 samplers, the scene |
| Buffer address, push constants | `gpuAddress`, `setBytes` in slot 1 |
| Memory of all resources is resident | Residency set. GPUs without it (AMD, Intel) get every resource listed for each encoder |
| Pipeline barrier | Memory barrier inside a concurrent compute encoder, one fence between encoders |
| Instance records | A small compute pass turns them into Metal's records before each scene build. An instance without a mask or shape points to a spare triangle |
| Pipeline cache | `MTLBinaryArchive`, also in `pipelines.bin` |
| Timestamps | Counter samples between dispatches. Where a GPU samples only at encoder borders (Apple), one entry `frame` |

Resources are untracked, the render graph alone orders the work.

Needs a GPU with ray tracing in compute shaders and argument buffers of tier 2. The iOS simulator has no ray tracing.

## Shaders
- `thrust-shader` asks Slang for Metal source on a Mac. The code starts with four words: the group size, which Metal takes at dispatch and not from the shader, and the length of the text.
- Metal has no unbounded arrays of textures, so `common.slang` declares the table as a `ParameterBlock` when `__METAL__` is set.
- Slang 2026.24 drops `RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH` for Metal. `complete_flags` puts it back.
- Mathematics are relaxed, not fast: shaders test for NaN, and fast mathematics removes such tests. Relaxed took 8 % off the frame of `layers`.
- The first start compiles for minutes on AMD, whose driver builds ray tracing in software: 52 s for `lighting` and 90 s for `compose` on a Radeon Pro 5300M. Later starts take 1 to 4 s.

## Not there yet
Mesh shaders, and with them the raster path of the first hit, particles, lines and the sheet. VR and DLSS stay with Vulkan.

## iPhone
`traced_window` shows the village of the raster examples. The phone has no shader compiler, so it reads a pack made on the Mac:

`cargo run --release -p thrust-render --example traced_window -- --frames 1 --save-pack FOLDER/village.pack`, then
`IOS_DEVICE=.. IOS_PROFILE=.. bash tools/ios.sh device thrust-render traced_window --files FOLDER`.

## Acceptance
- `layers` passes: the picture is at most 1.7 of 255 off the path tracer.
- `traced_window --frames 240` ends with 0 problems.
- `thrust-gpu` type-checks for Windows and Linux after a change of a shared file.
