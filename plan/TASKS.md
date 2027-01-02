# Tasks

Format: state, id, specs, work, acceptance. States: space open, `~` active, `x` done. Edit states with `tools/task.sh`.

## M0 Foundation
- [x] M0.1 | 001, 009 | Create the Cargo workspace with shared lints, profiles and rustfmt settings, and `thrust-core` as the only crate | `check.sh` and `test.sh` pass
- [x] M0.2 | 001 | Add a tool that verifies crate layers from `cargo metadata` and call it in `check.sh` | An upward dependency in a fixture fails
- [x] M0.3 | 001, 009 | `Slots` of `thrust-core`: places with generations, used by the worlds of the renderers | Old ids stay dead in a test. A typed pool was not needed
- [x] M0.4 | 001, 009 | Frame arena: not built, lists that keep their room do the same work | Nothing is allocated in a steady frame, `steady` tests and benchmarks count it
- [x] M0.5 | 001, 006 | Error type with stable codes and structured log events | Repeated events are folded in a test
- [x] M0.6 | 009 | Benchmark harness and `bench.sh` with stored baselines, allocation counting and tagged memory with peaks | A planted slowdown and a planted memory increase are both reported
- [x] M0.7 | 009 | `cargo deny` configuration (`deny.toml` exists) and CI on Linux and Windows | CI passes on a clean clone

## M1 GPU bring-up
- [x] M1.1 | 002, decisions | Bindings for Vulkan: `ash` carries everything in use, D2 stays | Decision recorded
- [x] M1.2 | 007 | Window, event loop and input snapshot in `thrust-platform` | Resize, minimize and close work
- [x] M1.3 | 002 | Instance, device selection, `GpuCaps`, validation routed to structured errors | Used by every example
- [x] M1.4 | 002 | Memory, buffers, images, destruction after the frames that may still read them | Spec 002, `bash tools/pictures.sh --validation`
- [x] M1.5 | 002 | Swapchain, frame pacing, two frames in flight | Specs 002 and 039, example `pacing`
- [x] M1.6 | 002, 006 | Offscreen target, Slang, pictures in PNG, comparison with kept pictures | `bash tools/pictures.sh`
- [x] M1.7 | 009 | Times of the GPU for each pass | `Gpu::wait_frame`, budgets in spec 009

## M2 World and app
- [x] M2.1 | 005 | `thrust-jobs`: work stealing, parallel loops, ordered reductions, job graph | Miri clean, no allocation in steady state
- [x] M2.2 | 005 | `thrust-ecs`: world, queries, commands, families, schedule | Model test, one and many workers give one hash, faster than `bevy_ecs`
- [x] M2.3 | 005 | `thrust_core::parallel` stays for loading and baking: a place without `Jobs` can use it, and no frame does | Spec 005
- [x] M2.4 | 001, 005 | `thrust-app`: fixed steps, a `Schedule` inside `Game::step`, no plugins | Spec 076

## M3 Render graph
- [x] M3.1 | 003 | `thrust-graph`: compiler, transient memory, executor, and all passes of `thrust-render` on it | Compiler tests without a GPU, cached 50-pass graph within budget, ThrustVillage without validation messages
- [x] M3.2 | 002 | Reload Slang shaders while a project runs | An edited shader shows without a restart

## M4 GPU-driven raster
- [x] M4.1 | 004 | Clusters, two-phase culling and a visibility buffer, dense meshes traced, used in ThrustVillage | Same image as tracing alone, faster in ThrustVillage, 100 000 instances measured

## M5 Agent tooling
- [x] M5.1 | 005, 006 | `thrust-reflect`, exact world snapshots and state hashes | A restored world and a replay in a new process give the same hash
- [x] M5.2 | 006 | `thrust-agent`: info, query, change, time, see, state over a loopback socket | Default answers under 2 KB, strangers without the token get no answer
- [x] M5.3 | 006 | `thrust-mcp`: seven tools, start, attach and stop a project | A test plays the headless sample through the bridge
- [x] M5.4 | 006 | Scenarios as ordinary tests with saved evidence | A failing scenario prints one report with working paths
- [x] M5.5 | 006 | Exploration with random and guided input | Planted invalid numbers, stuck states and lost entities are found and replay
- [ ] M5.6 | 006 | Use the interface in ThrustVillage, with pictures from the GPU | An agent walks through the village and compares pictures
- [x] M5.7 | 006 | Reference task with planted bugs of graded difficulty | An agent finds and fixes them through the interface only

## M8 Hot reload
- [x] M8.1 | 007 | `thrust-reload`: project code as a library, types moved by field name | 100 reloads keep the state hash and world memory, a changed layout keeps its values

## Later, requested by the owner
- [x] X.1 | 008 | Texture streaming: the GPU records the mip level each texture needs, a fixed-size pool loads and evicts mips | A scene with 8 GB of textures runs in a 2 GB pool without visible gaps
- [ ] X.2 | 011, 013 | VR view through `thrust-xr` | ThrustVillage in stereo at the headset rate
- [x] X.3 | 013 | Cloth self-collision | A folded flag does not pass through itself

## Graphics ideas, by priority
Blocks ordinary games:
- [x] X.4 | 002, 004 | Dynamic scene: add and remove instances, meshes, materials and lights after `load_scene` | Spawning and removing 1000 instances a frame leaks nothing and does not stall
- [x] X.5 | 004 | Skeletal animation and morph targets on the GPU, with glTF import, structure refit and motion vectors | 100 animated characters within a measured budget, no ghosting
- [x] X.40 | 017 | Players, layers, inverse kinematics, spring bones, retargeting and ragdolls with muscles | The `people` example walks on steps, reaches, falls and gets up
- [x] X.42 | 032 | Third-person character with camera, live animation, ragdoll and its own model | The `third_person` example walks, jumps, falls and gets up
- [x] X.41 | 017 | Shared poses and level of detail for crowds, clip compression | 1000 animated characters within a measured budget
- [x] X.6 | 004 | Local lights: spot, area and IES lights, lit by day as well as at night | Each type matches the path tracer within the error threshold
- [x] X.7 | 004 | Light grid or light tree in place of the loop over all lamps | 1000 lights cost close to 10 in a benchmark
- [x] X.8 | 004 | Emissive meshes sampled as light sources | A glowing mesh lights a room like the path tracer
- [x] X.9 | 004, 013 | GPU particles: sparks, debris, magic, tracers | A fixed pool of 100 000 particles, no allocation per frame
- [x] X.10 | 004 | General transparent material: glass with refraction, tint and roughness | Matches the path tracer within the error threshold
- [x] X.11 | 004 | Decals: bullet holes, dirt, blood, signs | Visible in primary rays and reflections, fixed limit

Widens the range of projects:
- [x] X.12 | 004 | Material layers: clearcoat and sheen | Unused layers cost nothing
- [x] X.13 | 004 | Subsurface scattering for skin | Matches the path tracer within the error threshold
- [x] X.38 | 004 | Anisotropic highlights for brushed metal and hair | Matches the path tracer within the error threshold
- [x] X.39 | 004 | Rough metal reflects the ground below it, now it shows a dark horizon | The blue ball of the `layers` example matches the path tracer
- [x] X.14 | 030 | Hair and fur of real strands | The `fur` example stays near the path tracer, a flock in ThrustVillage has a measured cost
- [x] X.15 | 002, 004 | Project-defined material shaders in place of scene-specific flags such as `TARMAC` and `BIRCH` | A sample adds a material without an engine change. Done for OpenGL (`surfaces` example), Metal (`metal_looks`) and `thrust-render` (`dressed` example)
- [x] X.16 | 029 | GPU sprites, 2D shapes, sharp text and UI drawing | 10 000 sprites in one benchmark, text sharp at any scale
- [x] X.17 | 006 | Debug lines and shapes | Costs nothing when unused
- [x] X.18 | 028 | Orthographic camera, split screen and render to texture | A sample shows two views and a minimap
- [x] X.19 | 004, 008 | HDRI environment maps | A loaded map lights the scene and shows in reflections
- [x] X.20 | 004 | Large worlds by origin shifting per view, open question Q5 | No jitter 100 km from the origin

Performance and hardware reach:
- [x] X.21 | 002, 004 | Opacity micromaps for leaves and other cutouts (measured and not built, D88) | Measured in ThrustVillage, kept only if faster
- [x] X.22 | 002, 003 | Async compute, first for acceleration structure builds | Measured in ThrustVillage, kept only if faster. Not worth it, see D110
- [x] X.23 | 004 | Radiance cache as the cheap tier of global illumination | Faster than resampled tracing, error recorded against the path tracer
- [x] X.24 | 004 | FSR and XeSS upscaler providers | Switch at run time, missing library falls back
- [x] X.25 | 004 | Frame generation | Frame pacing and added latency measured
- [x] X.26 | 002 | Low-latency mode such as Reflex | Input latency measured before and after
- [x] X.28 | 018 | `load_scene` frees the memory of the scene before it | Loading a scene 20 times keeps memory constant
- [x] X.29 | 002 | Keep compiled pipelines in a cache file of the engine (`pipelines.bin`), because the driver drops its own when it is full | The second start of ThrustVillage compiles nothing, whatever the state of the driver cache
- [x] X.30 | 004 | Bloom without square edges around very bright small sources | The night picture of the `particles` example shows round halos
- [x] X.31 | 022 | `thrust-gl`: lamps, decals, glass and particles of `SceneDesc` | A scene with each of them is recognizable next to the Vulkan picture
- [ ] X.32 | 022 | Run `thrust-gl` on an Android phone and an old PC | The village street runs on both, with measured frame times. The Android package is ready: `040-android.md`
- [x] X.60 | 040 | Android: package script, entry, touch, sound, life cycle, tested in the emulator | `tools/android.sh run thrust-gl phone` passes
- [x] X.35 | 026 | `thrust-metal`: the raster renderer on Metal | `metal_compare` below 1 of 255, `metal_moving` passes with Metal validation
- [x] X.43 | 041 | Build for the web: WebAssembly with SIMD and threads, WebGPU with WebGL 2 as fallback, small download, streaming assets | An example starts in Chrome, Edge and Firefox, with measured size, start time and frame time next to the native build
- [ ] X.36 | 026 | Run `thrust-metal` on an Apple GPU | `metal_village`, `metal_moving` and `metal_window` pass, with measured frame times
- [ ] X.37 | 007 | Gamepads on macOS: try a real pad, add vibration | A pad connected while a game runs works without a restart
- [x] X.33 | 023 | Glass pass below 2 ms with two eyes, now 3.0 ms in a room full of panes | `thrust-vr-lab --tour shots --measure 0.45 --only glass`
- [ ] X.34 | 021 | A long run in a worn headset, with times per pass and the lens mask on and off | 10 minutes without a missed frame at the rate of the headset
- [x] X.27 | 033 | Raster-only path for GPUs without ray query | ThrustVillage runs with ray query disabled
- [x] X.50 | 035 | `thrust-navigation`: walkable mesh, search, avoidance in groups, simple behaviour | 200 walkers pass a narrow door, 1000 walkers cost less than 1 ms a step
- [x] X.51 | 042 | Things that break into pieces where they are hit | The `breaking` example breaks a wall, a pane and a crate

What other large engines have and this one lacks, in the planned order:
- [x] X.70 | 044 | Full-screen effects written by the game | The `screen_effects` example passes
- [x] X.71 | 045 | Vehicles: wheels, springs, tyre grip, drive and brakes, headless | A car drives a course, brakes, climbs and lands a jump, 100 cars within a measured budget
- [x] X.72 | 046 | Smoke, fire and explosions as simulated volumes that light and shade the scene | Smoke flows around a box, matches the path tracer, measured in ms and MB
- [x] X.73 | 017 | Blend spaces for gaits by speed and direction | Feet of the mannequin do not slide between walk and run
- [x] X.74 | 017 | Motion matching on top of X.73 | Clip choice by trajectory within a measured budget
- [x] X.75 | 047 | Soft bodies and metal that dents | A soft ball keeps its volume, a hit panel stays dented
- [x] X.76 | 049 | Water that pours and fills vessels | A tank fills to the right level and spills over
- [x] X.77 | 048 | Cutscenes: timeline of cameras, clips, sounds and events | A scene plays the same at any frame rate and can be scrubbed
- [x] X.78 | 050 | Video on screens and in the interface | A clip plays in step with its sound
- [x] X.79 | 051 | Faces: lip shapes from sound and recorded expressions on morph targets | A spoken line moves the lips in time
- [x] X.80 | 052 | Text for all scripts: shaping, right to left, fallback fonts | Arabic and Hindi match a reference
- [x] X.81 | 053 | World streaming in tiles, roads along curves and placement rules | A walk of 10 km with constant memory and no missed frame
- [x] X.82 | 054 | Virtual textures: only seen parts in memory | Scene with 10 times the texture memory of its budget
- [x] X.83 | 055 | Virtual geometry: clusters of detail streamed from disk, for raster and rays | 1 billion unique triangles within a fixed memory budget
- [x] X.84 | 056 | Baked light for the raster renderers | Indoor scene close to the path tracer on OpenGL
- [x] X.85 | 057 | Multiplayer: snapshots, prediction and correction | Two programs stay in step at 100 ms delay and 5 % loss
- [x] X.86 | 058 | Rollback and lockstep between players without a server | Two and four players stay the same with delay and loss, a difference is found
- [x] X.87 | 059 | Encrypted packets | A match goes on while packets are repeated and changed, a false server gets no player
- [x] X.88 | 060 | Rooms: players meet by a code, a list or in the local network | Direct ways through simulated routers, over the broker where there is none
- [x] X.89 | 061 | Interface: widgets for menus on every renderer, by mouse, keys and gamepad | Same picture with OpenGL and Vulkan, no allocation, headless tests
- [x] X.90 | 062 | Music from compressed files, groups of sounds | Seamless loops in three formats, a change exact on the bar, nothing allocated in the audio thread
- [x] X.91 | 063 | Actions with keys and buttons the player chooses | Rebinding with rivals, kept as text, headless tests
- [x] X.92 | 064 | Save slots with a copy before, versions and writing in the background | Every damaged byte is noticed and the copy is read
- [x] X.93 | 065 | Translations with plural forms and numbers | Forms of 13 rules, mistakes named by line, headless tests
- [x] X.94 | 066 | Ropes between places and bodies, winches, cutting and tearing | 200 kg on 0.2 kg of rope within 2 cm, the time of a pendulum within 3 %
- [x] X.95 | 067 | Ground of voxels that is dug and filled, with contacts and saving | A closed tunnel through chunks with its volume within 3 %, a body falls into a new hole
- [x] X.96 | 068 | Voice chat: microphone, gate, Opus, a buffer for lost and late packets, quick messages | At 10 % loss and 60 ms jitter under 3 % of spoken time is silent, headless
- [x] X.97 | 069 | Reports of crashes with the cause, the last lines and the stack | Child programs that panic, touch forbidden memory and fill the stack leave a readable report
- [x] X.98 | 061 | Choosing, copying and pasting in text fields, long texts follow the caret | Headless tests with words, accents and the mouse
- [x] X.117 | 074 | Stills: path settings, rendering until a noise limit, linear light in and out | Noise halves with four times the samples, repeated runs agree, developed light gives the same picture
- [x] X.99 | 029, 020, 006 | Sheets, particles and debug lines without mesh shaders | The same pictures from vertex shaders, no slower on the RTX 3060 Ti
- [x] X.116 | 002, 004 | Faster first start: work kept while compiling, longest shaders first, unused branches cut before the driver, playing before all is ready | Time to the first picture and to all effects without any cache, before and after
- [~] X.100 | 070 | One command packs a game for Windows, Linux and Android, with its assets, icon and version | A packed example starts from a clean folder
- [x] X.101 | 071 | Steam, left to the game (D126) | The engine names no shop
- [x] X.102 | 086 | Small updates and mods: signed patches of packs, sandboxed code | A patch carries only changed parts, a hostile mod can neither read files nor hang the game
- [x] X.103 | 067 | Digging: kinds that blend, coarser chunks far away, cut off pieces that fall | No hard edges and no gaps between levels, a cut pillar falls as a body
- [x] X.104 | 020 | Particles with shadows and light, mirrored everywhere, trails and models as particles | Pictures with and without each, measured cost
- [x] X.105 | 030 | Hair that moves and touches the body, highlights of lamps | A turning head swings its hair without hair in the skin
- [x] X.106 | 055 | Virtual geometry with several materials and copies that share memory, deforming models left out | Two copies take the memory of one
- [ ] X.107 | 004 | Light from ReSTIR PT | Less error than today against the path tracer in the same time
- [ ] X.108 | 038, 039 | FSR 4 and several generated frames | Measured on the cards at hand, other cards named as not tried
- [x] X.109 | 073 | Joints for games: hinge, slider, spring, ball, motors, limits, breaking | A door, a lever and a crane arm behave as computed by hand
- [x] X.110 | 008 | Large scenes: thousands of bodies on several cores | Measured with 1000, 5000 and 20000 bodies, the same result in each run
- [x] X.111 | 049 | Water that feels cloth and soft bodies, on several cores | Cloth floats and gets carried, faster than on one core
- [x] X.112 | 066 | Ropes that touch themselves and each other | A rope laid over another holds it
- [x] X.113 | 041 | WebGPU for browsers, WebGL 2 as fallback | The village street in Chrome beside WebGL 2, measured
- [ ] X.115 | 004, 024 | Realism: what gives a picture away beside photographs and the path tracer, in light, materials, air and lens | Pairs of pictures before and after, each change smaller in error against the path tracer
- [ ] X.114 | 009 | Search for errors and slow places in the whole engine, after X.99 to X.113 | Each finding fixed or written down, budgets measured again
- [x] X.118 | 020, 022, 026 | Particles in OpenGL and Metal cast shadows, light the scene, leave trails and fly as models; Metal is checked without a Mac | `embers` shows each extra and allocates nothing, `tools/apple.sh` and the shader test pass
- [x] X.119 | 075 | `thrust-rules`: a small optional module for facts and rules in the way of Datalog, for quests, dialogues and decisions | Rules load from text and again while running, only what changed is computed, fixed limits, every answer can be explained, a program without it does not grow
- [x] X.120 | 001, 010, 076 | `thrust-app`: an optional main loop with fixed step, interpolation, commands and orderly end | `kickabout` gives the same state hash without a window, with uneven frames and with a loop of its own
- [x] X.121 | 058, 064 | Bytes for `RigidBodies`: the state of `rapier3d` and everything around it, with a version | A world loaded in a new process goes on bit by bit
- [ ] X.122 | 005 | `portable` determinism, only when a game needs lockstep between systems (D116) | Windows and Linux give one hash after 10 minutes of a strategy game
- [x] X.123 | 009 | Fuzz targets for packets, packs, snapshots, IVF and rules. `tools/pictures.sh` runs the examples that check their own pictures | A planted error is found
- [~] X.124 | 009 | `MemoryReport` in `thrust-core`, filled by each owner of memory and shown by the agent | A planted increase is reported with its owner
- [x] X.125 | 002, 069 | Reports for a lost GPU with the last finished pass, and for native crashes on Linux | The marks of real frames name the pass, no loss was forced because it hangs the driver, a bad pointer in a test process leaves a report
- [~] X.126 | 061, 085 | Input methods for Chinese, Japanese and Korean, the clipboard on Linux, and a spec for accessibility | Text typed through an input method reaches a field
- [x] X.127 | 001 | Typed ids such as `LampId`. The same calls for both renderers exist as `SceneHost` | A lamp id where a mesh id belongs does not compile
- [x] X.128 | 080 | `thrust-minds`: behaviour of characters as text with conditions, wishes and deeds | 10 000 characters under 1 ms a step, errors with lines, a new text while the game runs
- [x] X.129 | 081 | `thrust-patterns`: maps grown from a sample | Every small square of a new map occurs in the sample, fixed cells stay, equal seeds give equal maps
- [x] X.130 | 082 | `thrust-physics`: layers of bodies and zones that notice who enters | Tests of pairs of layers, a run with zones has the same bits as one without
- [x] X.131 | 083 | `thrust-world`: entities shown by any renderer without the editor | `tumble` gives the same scene in OpenGL and Vulkan, a world at rest calls the renderer never
- [x] X.132 | 019 | Lamps drawn from the lamp tree where more than 32 reach a point | 3000 overlapping lamps cost about as much as 300, brightness within 7 % of the path tracer
- [x] X.133 | 033 | Virtual shadow maps for direct light: cached pages in fixed memory | A still scene draws no page, sharper near the eye than the cascades, measured against them
- [x] X.134 | 033, 056 | Bounced light without rays from probes or the screen | A red wall colours the floor beside it, measured on the village street
- [x] X.135 | 004 | Opacity micromaps, not built: D88 measured the most they could give, 0.4 to 0.8 of 10 to 13 ms in the village | Taken up again for a project whose plants are mostly cutouts
- [x] X.136 | 053 | Impostors for far trees and houses, measured and not built (D124) | The change cannot be seen in a flight, memory has a limit, measured
- [x] X.137 | 049 | An ocean with waves from a spectrum, and things that float on it | Waves repeat with a seed on every machine, measured
- [x] X.138 | 017 | Animation graph of states and blends, and motion matching | A character starts, turns and stops without sliding feet, no allocation per frame
- [x] X.139 | 037 | Sound shaped by the head, after a look at what the mixer does today | A sound behind differs from one before, cost per voice measured
- [x] X.140 | 010, 057 | Replays of matches and choice of what each player needs to know | A replay gives the same hashes, 200 players stay in the packet limit
- [x] X.141 | 012, 009 | Bit set, short lists without the heap, ring buffer, radix sort, measured and not built (D125) | Every structure has a user in the engine and a benchmark before and after
- [x] X.142 | 012 | Distance fields of meshes | Distances match brute force, one user in the engine
- [x] X.143 | 075, 080 | Faster rules and minds, names resolved once | Benchmarks before and after, same results in all tests
- [x] X.144 | 075, 080 | One way to attach a script language to the engine | A small new language is attached in a test without touching the others
- [x] X.145 | 061 | Interface for games and programs: tree, pictures, themes, touch, inventory, lists, layout check | Headless tests of every reported fault, no allocation, same picture with OpenGL and Vulkan
- [x] X.146 | 041 | Measured and not built (D128): compute shaders on WebGPU: culling, skinning, particles, and pipelines made without stopping the page | CPU time per frame of a crowded scene in Chrome falls, measured before and after
- [x] X.147 | 028 | Panini lens for wide pictures: `Lens::Panini`, `Settings::panini`, `Pane::place`, `Pane::ray` | `panini` matches the path tracer, a ball near the edge stays round, history follows a turning camera
- [x] X.148 | 027 | The Panini lens in OpenGL, Metal and WebGPU: `Effects::panini`, `Renderer::place`, `Renderer::ray` | `gl_panini` finds a round ball near the edge, WebGPU and WebGL 2 draw the same picture, Metal is checked by types only
- [x] X.149 | 012, 067 | Distance fields and dug ground are built faster with the same result | `bench.sh` before and after, equality tests to the byte
