# Decisions

Format: choice, reason, cost, and what would reverse it. Versions were checked on 2026-12-23.

## Accepted
| Id | Choice | Reason | Cost | Reverse when |
|---|---|---|---|---|
| D1 | Vulkan directly, no `wgpu` | Full control of ray tracing, queues and DLSS | More code | Never planned |
| D2 | `ash` for bindings | Thin and widely used | Released 0.38.0 is generated from Vulkan 1.3.281 headers. Newer extensions need a pinned upstream commit or a fork | M1 shows `vulkanalia` fits better |
| D3 | Vulkan 1.3 plus required features | Covers RTX and comparable GPUs | Drops old hardware | - |
| D4 | Descriptor indexing first, descriptor heap optional | Heap needs NVIDIA driver 610 or later, the reference machine has 591.86 | Two paths later | Heap support is common on Windows |
| D5 | Slang shaders | Modules, generics, reflection, SPIR-V output | Native compiler dependency in development. `shader-slang` 0.1.0 is young, so calling `slangc` is the fallback | Compile time or bugs block work |
| D6 | One backend, no backend trait | Vulkan already covers Windows and Linux | A second API would need a refactor | Still true for `thrust-gpu`. D70 adds a second renderer beside it |
| D7 | Render graph owns all synchronization | Correct barriers by construction | Up-front complexity | - |
| D8 | Custom ECS with an exit test | Snapshots, determinism, agent queries | Large `unsafe` surface. First comparison passed, spec 005 | Exit test in spec 005 fails |
| D9 | Static plugins, DLL reload in development only | Rust has no stable ABI | Two build modes | - |
| D10 | Upscaler as a provider interface | DLSS without vendor lock-in | Small indirection | - |
| D11 | Agent protocol as JSON lines, MCP as a separate process | Usable from tests and any client | One more process | - |
| D12 | Tooling in Bash and Python | Already present, cheap for agents to write | Needs Git Bash on Windows | Scripts outgrow it, then `cargo xtask` |
| D13 | No comments, no doc comments | Project owner's rule | API documentation lives in specs and samples | Owner decides |
| D14 | Headless by composition, simulation separated from presentation | Small servers, tests without a GPU | Gameplay plugins have two parts | - |
| D15 | Memory budgets equal in rank to time budgets | Project owner's core requirement | Tagging and limits everywhere | Owner decides |
| D16 | Four network models over one foundation, replication first | One engine for shooters, sandboxes and strategy | More tests | - |
| D17 | Optional cross-platform determinism | Needed for lockstep and rollback | Own math functions, no fused multiply-add in simulation | Measured cost is too high, then fixed-point for lockstep projects |
| D18 | Profiles are plugin sets | Different genres without forks | Interfaces must be general | - |
| D19 | Vendor features detected by trial, with an experimental state | Unlisted GPUs may still work | Extra start-up test | Vendor licence forbids it |
| D20 | Vertical slice first: the ThrustVillage demo, in its own folder, before M0 to M7 are complete | Owner's request, proves ray tracing and the frame budget early | The order of milestones | - |
| D21 | Primary visibility by ray query in compute | One path for all rays, simple code | Needs a ray tracing GPU | Replaced by D41 where mesh shaders exist |
| D22 | Dependencies in use: `ash`, `ash-window`, `raw-window-handle`, `winit`, `glam`, `bytemuck` | Vulkan, window and math without own bindings | Version updates | Measured cost |
| D23 | Asset dependencies: `gltf`, `image`, `texpresso`, `meshopt`, `zstd` | Import, block compression, simplification, packs | `meshopt` and `zstd` build C or C++ code | A cook-only crate separates them |
| D24 | Release packs: one zstd file with cooked assets and SPIR-V | Players need no SDK, sources or compiler | Players cannot edit assets | - |
| D25 | Own spatial structures in `thrust-spatial` | Index-based, no allocation in queries, no dependency | More code to test | - |
| D26 | `cpal` for audio output | Small, WASAPI without own bindings | - | Other platforms need more |
| D27 | `fontdue` for text in overlays | Rasterizes one font without system libraries | No shaping | Complex scripts |
| D28 | NGX SDK directly behind the feature `dlss`, `libloading` for the neural library | Vulkan support without Streamline | Own bindings | Frame generation is wanted |
| D29 | Own cloth solver in `thrust-physics` | Deterministic, headless, no dependency | No self-collision | Rigid bodies arrive with `rapier3d` |
| D30 | `rapier3d` for rigid bodies, wrapped by `RigidBodies` in `thrust-physics` | Mature contacts, sleeping and CCD, headless | About 30 more crates and its own `glam` version | A second physics backend |
| D31 | Texture streaming with a feedback buffer in `thrust-render` | Fixed video memory, short loading | Fine mips appear a few frames late | Sparse textures |
| D32 | RCAS after upscaling | Restores detail lost in temporal upscaling for little time | Can lift noise | DLSS sharpens itself |
| D33 | Rooms behind windows are real geometry with baked light volumes | Realistic at any angle, light bounces cost nothing per frame | 774 KB per room, needs a new bake when a room changes | Dynamic global illumination is fast enough |
| D34 | `crossbeam-deque` for work stealing | Tested on weak memory models, `research.md` advises against an own deque | Two small crates | A measured cost |
| D35 | `png` used directly in `thrust-asset` | Text in saved pictures, which `image` cannot write. Already built as part of `image` | - | `image` writes text |
| D36 | `reflect!` macro instead of a derive | No procedural macro and no `syn` build for projects | Fields are named twice | Field attributes are needed |
| D37 | `serde_json` for the agent protocol | Already built as part of `gltf`, well tested parser | - | - |
| D38 | MCP bridge written by hand, no `rmcp` | Three methods over standard input, no async runtime | Protocol changes are followed by hand | Resources or streaming are needed |
| D39 | Agent protocol only over a loopback socket | Projects print to standard output, and a running project can be attached | A token file | - |
| D40 | `winit` with X11 and Wayland on Linux, DLSS only on Windows | Both desktops without a second window layer. The Linux DLSS SDK is separate | ALSA headers at build time | DLSS on Linux is wanted |
| D41 | Primary visibility split per instance: mesh shaders draw meshes with large triangles, rays find the dense rest | Same triangles in both, no level of detail and no popping, raster cost bounded by pixels | Two paths to keep equal | A cluster hierarchy with levels of detail is measured faster |
| D42 | Graph passes carry a plain work value instead of a closure | No allocation per frame, compiler tested without a GPU | One `match` in the renderer | Plugins need their own passes |
| D43 | Emitters are described by numbers and grouped by how matter is drawn (volume, later particles and liquids), not by substance | Smoke, steam and fire need no engine change, one shader to optimize | Special looks have to fit the common parameters | A substance cannot be expressed with them |
| D44 | Project library with its own static copy of the engine, checked by a fingerprint, `libloading` in `thrust-reload` | No shared engine library, no cost when shipped. `wrap_systems` stays `#[inline]`: as an ordinary function it slowed `Schedule::run` from 200 to 345 ns per 100 empty systems | Old libraries stay loaded, parallel loops enter as guests | Load time or memory of the copies hurts |
| D45 | Changed types move by field name through reflection values | Works for any registered type, tested before the world changes | Slow for millions of rows, development only | Reloads with large worlds take too long |
| D47 | Own gamepad code over evdev and XInput, no `gilrs` | `gilrs` needs the `libudev` headers to build and a thread, two small files cover the usual pads | No mapping table for unusual pads, D86 adds PlayStation pads on Windows | - |
| D60 | Two eyes as two sets of passes in one graph after shared world updates, no multiview | Primary visibility is traced in compute, so no draw exists to share. Transient images are reused by the second eye | Tracing costs twice | Raster becomes the main path |
| D61 | `openxr` without a loader. `thrust-xr` loads the active runtime and negotiates with it, about 100 lines | Building the loader needs CMake that knows the installed compiler, and would break every build of the workspace where it does not. A loader library would have to be shipped | No API layers | A runtime does not work this way |
| D62 | `DeviceHost` passes Vulkan infos and handles as untyped pointers between `thrust-gpu` and `thrust-xr` | The runtime must create the instance and device, and Vulkan types stay inside `thrust-gpu` | Both sides rely on a documented meaning, recorded in `specs/safety.md` | OpenXR offers another way |
| D70 | OpenGL 3.3 and ES 3.0 as a second renderer in `thrust-gl`, not as a backend of `thrust-gpu` | Owner's request: old PCs and phones. The ray traced renderer needs features that the baseline lacks, and an abstraction would slow it down | Effects are written twice or missing | Phones with good Vulkan drivers are the only target |
| D71 | Scene types in `thrust-scene`, re-exported by `thrust-render` | A program with only OpenGL must not build Vulkan, existing code stays unchanged | One more crate | - |
| D72 | `glow` for OpenGL functions | Thin, one interface for desktop and ES, no build step | Small loader cost at start | - |
| D73 | `glutin` for contexts, inside `thrust-platform` behind the feature `gl` | WGL and EGL for Windows, Linux and Android on top of `raw-window-handle`, which is already used | WGL cannot work without a window, so tests use a hidden one | Only EGL platforms are left |
| D74 | Own ETC2 and EAC encoder in `thrust-asset` | About 200 lines, only the simple block modes, runs when assets are cooked | Lower quality than large encoders | Block artefacts are visible |
| D75 | `thrust-gl-kit` next to `thrust-gl` | A game with its own look needs reflections, bloom and vector text. On Intel HD Graphics 3000 terrain, trees and water of Fjord Run alone took 15.1 ms in `thrust-gl` without shadows, the whole game takes 12.6 ms with the kit, both at 70 % render scale | Two OpenGL crates, features are not shared | `thrust-gl` takes custom shaders and is as fast on old GPUs |
| D76 | `Painter` in `thrust-gl` with `ab_glyph` for letters | Ordinary programs need real text. `ab_glyph` reads outlines on demand, `fontdue` converts the whole font at start. Already built as part of `winit` | A second font library beside `fontdue` in `thrust-render` | Shaping of complex scripts is needed |
| D77 | Metal as a second backend of the raster renderer. The CPU side moved from `thrust-gl` to `thrust-raster`, generic over `Backend` | Macs have no ray query and an OpenGL that Apple stopped at 4.1. Both renderers need the same culling, lamps and sky, and a type parameter costs nothing at run time | Shaders exist in GLSL and MSL, kept alike by `metal_compare` | A shader language covers both |
| D78 | `objc2` and its framework crates for Metal, AppKit and QuartzCore, built only on macOS | Generated from Apple's headers, maintained, already in the tree through `winit` and `glutin`. `metal-rs` is deprecated in their favour | Long method names, many calls are `unsafe` | - |
| D79 | Metal shaders compiled from source at start | The offline compiler comes only with Xcode | Start takes longer the first time, macOS keeps the result | Start-up time hurts |
| D80 | GameController framework through `objc2-game-controller` for gamepads on macOS | Apple's own interface, knows the layout of all common pads and needs no permission. Raw HID would need a mapping per pad | Vibration needs CoreHaptics as well | Vibration on macOS is wanted |
| D81 | `Painter` in `thrust-raster`, generic over `Canvas` | The same letters and quads for OpenGL and Metal, only about 150 lines per API | `thrust-raster` depends on `ab_glyph` | - |
| D82 | Depth pass before shading on GPUs that do not hide covered pixels themselves | Measured: 17 to 23 % less GPU time where grass and houses cover each other, no change on open water. Sorting instances from near to far gave 2 % and was dropped | Vertices of solid meshes are processed twice | A scene is limited by vertices |
| D83 | One set of shader formulas for OpenGL and Metal, in GLSL that is also valid Metal inside a struct | About 450 lines were written twice and had to be changed twice. No translator, no build step, no dependency, pictures differ from the old ones by at most 1 of 255 | The shared files follow a few rules (`027-shared-raster.md`) | A third raster API needs another language |
| D84 | Order of the passes in `thrust-raster`, backends only set state | The depth pass written for Metal came to OpenGL without own code | `Backend` has nine drawing methods in place of one | A backend needs another order |
| D85 | Far shadow cascades are kept for some frames | Shadows took 12 of 21 ms on Intel UHD 630 in `village`. Now 16.1 ms | Shadows far away follow up to seven frames late, frames differ in cost | Far shadows visibly lag |
| D86 | Letters of the sheet are drawn from their curves with `ab_glyph`, no distance field | A field of 48 texels per em was 5 % off at 14 pixels and had round corners and wavy edges at 400. Exact area is 1.5 % and 0.6 % off, and a page of 10 000 letters takes 0.44 ms | Cost grows with the curves of a letter. `fontdue` stays for the overlay canvas | Scripts with hundreds of curves per letter fill the screen |
| D87 | `gilrs` on Windows beside XInput, only for pads XInput does not see | PlayStation, Switch and older pads work without Steam Input, with a maintained table of layouts. XInput stays for the usual pads and vibration, Linux keeps its own code without `libudev` | Brings the `windows` crate and a reading thread, no vibration on these pads | Own reading of these pads is needed for vibration or motion |
| D88 | No opacity micromaps | With every alpha test of the lighting and visibility rays removed, which no micromap can beat, ThrustVillage gained 0.4 to 0.8 of 10 to 13 ms. Most leaves are real triangles already | Cutout leaves keep their alpha test | A project whose plants are mostly cutouts |
| D90 | FSR SDK 2.4 and XeSS SDK 3.0 through their signed Vulkan libraries and own bindings, `libloading` behind the feature `upscalers` | AMD ships a Vulkan library again since 2.4, so no C++ build of its sources is needed. Both licences allow to pass the files on unchanged with their text | Windows only, 36 and 78 MB beside the program. `libxess.dll` is opened at every start of a program that has it | A vendor ships Linux libraries, or the interface breaks |
| D95 | Head and ears by formula, no measured filters | No data, no licence, a few operations per sample instead of a convolution, moves without switching between filters | Height and front against back are weaker than with filters of the own ears | A small set under a free licence is clearly better in a listening test |
| D96 | One echo with fixed delay lines for all sounds, set by rays around the listener | Constant cost, no baking, follows doors and new walls by itself | A sound in another room gets the echo of the listener's room | Large halls next to small rooms sound wrong |
| D97 | WebGL 2 through the ES 3.0 path of `thrust-gl` for browsers, WebGPU later | The same scene code and shaders run in Chrome, Edge and Firefox with small additions. WebGPU needs a third backend and shaders in WGSL (`041-web.md`) | No compute, no indirect draws in browsers | A scene in a browser is limited by draws |
| D98 | `wasm-bindgen`, `wasm-bindgen-futures`, `js-sys`, `web-sys` and `web-time`, only for `wasm32` | `winit` and `glow` bring all of them already. Hand-written glue would have to be kept in step with them | The command line tool has to match the version in `Cargo.lock` | - |
| D99 | Packs for browsers without compression, sent with Brotli | The browser unpacks while loading, and `zstd` is C, for which there is no compiler here for WebAssembly | The server has to send `.br` files | - |
| D100 | Own frame generation from motion vectors and depth, no vendor library | Three small compute shaders on any GPU, with vectors the engine already has. The RTX 3060 Ti has no DLSS frame generation. FSR (SDK 1.1.4, or 2.4 with Vulkan) brings optical flow for shadows and reflections, but also a library, its own swapchain and more memory. It was read about, not measured here | Shadows, reflections and particles are only blended | Those blends disturb, or an RTX 40 is at hand for DLSS |
| D101 | Low latency with an own waiting rule and `VK_NV_low_latency2`, without `VK_AMD_anti_lag` | The own rule works on every GPU. `ash` 0.38 has no bindings for the AMD extension and no AMD GPU is here to test it | AMD GPUs use the path of the engine | An AMD GPU is at hand |
| D102 | `winit` as a development dependency of `thrust-render` | The `pacing` example needs a window that does not take the keyboard, which `thrust-platform` cannot open | None, it is already in the tree | `thrust-platform` opens windows without focus |
| D105 | `NativeActivity` through the `android-native-activity` feature of `winit`, no Java and no Gradle. No new direct dependency: `android-activity` and `ndk` come with `winit` | A package is a library, a manifest and a style. One script with `aapt2`, `zipalign` and `apksigner` makes it | No text input method and no shop libraries, which need Java | Purchases, adverts or typing are wanted: `android-game-activity` |
| D106 | The Android process ends with its activity, through an own entry function that hooks the end | `winit` allows one event loop per process and swallows the end of the activity, so a second start would hang | A program cannot stay alive without its window | `winit` reports the end |
| D107 | ETC2 for phones, no ASTC | Every ES 3.0 device reads ETC2, one pack fits all, and the encoder exists | ASTC is better at the same size | Block artefacts are visible on a phone |
| D108 | AV1 through `rav1d` 1.1 without assembler, in `thrust-video` | Free of licence fees, one decoder for all platforms, BSD-2. `rav1d-safe` is faster without `nasm` but AGPL, the decoders of the systems differ on each one | 3 to 4 times slower than with assembler, about 25 s to compile, only for programs that use the crate | Vulkan video decoding is common, or 4K clips are needed |
| D109 | `harfrust` 0.16 for shaping and `unicode-bidi` 0.3 for direction, in `thrust-text` | HarfBuzz in Rust, kept by the HarfBuzz project, MIT, the same results. `rustybuzz` is its older form. Shapers of the systems differ on each one | A second reader of fonts beside `ab_glyph` | One crate reads, shapes and draws fonts |
| D110 | No async compute queue for ray structures | Leaving out every build and refit saves at most 1.4 ms of 15 in ThrustVillage, and the graph already overlaps them with the sky and raster passes. Three more submissions a frame would eat much of the rest | One queue for all passes | A pass that is long, independent of the frame's rays and measured |
| D111 | `snow` for encrypted packets, not in browsers | The Noise protocol as WireGuard uses it, in pure Rust, with a mode without order for UDP. Own cryptography is out of the question, and QUIC or DTLS bring streams or C code that are not needed | About 30 small crates | An advisory that is not repaired |

## Candidates to confirm when first needed
`gpu-allocator` for GPU memory, `winit` for windows (0.31 is still beta, so compare the stable release and direct Win32), `glam` for math, `meshopt` for meshlets, `gltf` for import, `tracy-client` for profiling, `rapier3d` for physics.

## Open questions
| Id | Question | Needed by | Current lean |
|---|---|---|---|
| Q2 | DLSS licence terms for redistribution in a public release | First publication | Include the licence and attribution, never a modified library |
| Q3 | Licence of ThrustEngine itself | First publication | Owner decides |
| Q4 | Minimum GPU for shipped projects | M4 | Any Vulkan 1.3 GPU for raster, RTX class for ray tracing |
| Q5 | Large worlds: 64-bit positions or origin shifting | Answered | Cells of whole numbers and a shifting origin, `031-large-worlds.md` |
| Q7 | Official DLSS 5 path on RTX 50 hardware | Access to such a GPU | The signed library is prepared but untested |
