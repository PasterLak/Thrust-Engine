# 033 Ray traced renderer on Metal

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
- AMD's compiler gets `takePixel` wrong when it returns early and then calls `isShared`: every pixel counted as shared and surfaces stayed black. With one exit the answer is right. When a pass seems to do nothing on AMD, cut the shader down to its first test and paint the answer.
- The first start compiles for minutes on AMD, whose driver builds ray tracing in software: 52 s for `lighting` and 90 s for `compose` on a Radeon Pro 5300M. Later starts take 1 to 4 s.

## Mesh shaders
Particles, lines, panes and the sheet are drawn with mesh shaders as on Vulkan. `screenUp` turns the picture, whose vertical axis is the other way round. A list address in the push constants is a typed pointer (`PUSH_LIST`): the compiler of the AMD driver crashes on one put together from two words.

AMD's Navi 1x GPUs can hang when a mesh group puts out no triangle at all. Mesa answers with one empty triangle, and so do these shaders on Metal (`FEWEST_TRIANGLES`). Before that, `crowd`, `stereo`, `particles` and once `traced_window` made macOS restart a Radeon Pro 5300M. `traced_window` runs since then, the other three have not run again: whether the change cures them is open.

The first hit is drawn with mesh shaders only on Apple GPUs (`GpuCaps::mesh_clusters`), elsewhere rays find it at every size. It runs on an A19 Pro.

AMD cannot place acceleration structures in heaps, so the mesh pool makes each one by itself there.

## Not there
VR and DLSS stay with Vulkan.

## iPhone
`traced_window` shows the village of the raster examples. The phone has no shader compiler, so it reads a pack made on the Mac:

`cargo run --release -p thrust-render --example traced_window -- --pack-only FOLDER/village.pack`, then
`IOS_DEVICE=.. IOS_PROFILE=.. bash tools/ios.sh device thrust-render traced_window --files FOLDER`.

The pack holds the compiled shaders and needs no GPU to make. Make it again after every change of a shader, otherwise the phone runs the old one.

With `--picture NAME` the last frame is kept in `Library/Caches` of the app, `xcrun devicectl device copy from --domain-type appDataContainer` fetches it.

## Finding GPU faults
- `MTL_DEBUG_LAYER=1` puts every pass into its own encoder with its name, and a lost device names the passes that failed. The named pass can be a victim: a stray write of one shader breaks the commands of another.
- `MTL_SHADER_VALIDATION=1` names the shader line. The pipeline archive is left out then, Apple's layer crashes on it. The first start takes two minutes on an A19 Pro.
- A material without a texture has the entry `NO_TEXTURE`. `sampleMap` and `sampleStretched` answer white and leave no note for the streamer. Before that the sea bed of `village` read entry 65535 of the image table and wrote 254 KB behind the feedback buffer, which ended in a page fault on the phone in 6 of 6 starts.

## Acceptance
- `layers` passes: the picture is at most 1.7 of 255 off the path tracer.
- On a Radeon Pro 5300M (software ray tracing) `people`, `glass` and `lamps --many` end with 0 messages. The path traced references take longer than one GPU turn, so `skin`, `layers`, `fur` and `lamps` were run there in parts, some with fewer samples.
- `traced_window --frames 240` ends with 0 problems, on an iPhone `--frames 12` with shader validation reports nothing.
- `thrust-gpu` type-checks for Windows and Linux after a change of a shared file.
