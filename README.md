<div align="center">

<img src="docs/media/logo.svg" alt="Thrust Engine logo" width="160">

# Thrust Engine

**A ray-traced engine in Rust and Vulkan, made for code and AI agents first.**
*Games, apps and simulations. Prefer to click? There is an [editor](https://github.com/PasterLak/Thrust-Engine-Editor) too.*

![Rust](https://img.shields.io/badge/Rust-2024_edition-F0401F?style=for-the-badge&logo=rust&logoColor=white)
![Vulkan](https://img.shields.io/badge/Vulkan-ray_queries-AC162C?style=for-the-badge&logo=vulkan&logoColor=white)
![Slang](https://img.shields.io/badge/Shaders-Slang-2F6BFF?style=for-the-badge)
![Platform](https://img.shields.io/badge/Windows_%7C_Linux_%7C_macOS-x64-0B7BD1?style=for-the-badge)
![License](https://img.shields.io/badge/License-MIT-3BA55D?style=for-the-badge)

<img src="docs/media/hero.jpg" alt="Snowy mountains and a fjord at sunset, seen through spruce branches" width="100%">

[Features](#features) · [Gallery](#gallery) · [Performance](#performance) · [Getting started](#getting-started) · [Architecture](#architecture) · [Roadmap](#roadmap) · [Editor](https://github.com/PasterLak/Thrust-Engine-Editor)

</div>

> [!NOTE]
> Early stage: everything listed here works today, but the API still changes.

## Why Thrust

- 🔦 **Ray tracing first.** Shadows, reflections, bounce light and refraction are traced, and a built-in path tracer shows what the picture should look like.
- ⚡ **Built for speed.** GPU-driven, with fixed memory limits and a steady frame that aims for zero heap allocations.
- 🧩 **Code first.** A project is a normal Rust crate: easy to diff, review and automate.
- 🤖 **Made for AI agents.** An agent or a test can read, change, step and replay a running project through MCP.
- 🎛️ **An editor if you want one.** [Thrust Editor](https://github.com/PasterLak/Thrust-Engine-Editor) is a separate program built on the engine, with scenes, blocks, Rust and C# scripts. The engine never needs it.
- 🖥️ **Headless when needed.** Physics, animation and ECS run without a window, GPU or audio.

## Features

### Rendering

| | |
|---|---|
| **Light** | Ray-traced shadows, reflections and global illumination, ReSTIR-style resampling, a radiance cache for weaker GPUs, volumetric fog, path-traced photo mode |
| **Offline rendering** | Path-traced stills from the same scenes, up to 64 bounces, to a sample count or a noise limit, saved as PNG and linear HDR |
| **Lamps** | Point, spot, rectangle, IES profiles and glowing meshes. 1000 lamps cost 1.6 times the frame time of 10 |
| **Materials** | Skin, hair and fur from real strands that swing with the head and shine under lamps, lacquer, velvet, brushed metal, tinted and frosted glass with coloured shadows and caustics |
| **Water** | FFT ocean with foam, caustics, refraction, wakes and wet shores |
| **Sky and weather** | Ray-marched clouds, rain, snow, rainbow, northern lights, seasons, HDR environment maps |
| **World** | GPU terrain detail, grass that bends underfoot, footprints, decals, objects added and removed at run time |
| **Effects** | GPU particles that bounce off the scene, throw shadows, light it, show in mirrors, leave trails or are whole models, lit smoke and steam, fire and explosions simulated as gas that flows around things |
| **Geometry** | Render graph, mesh shaders, two-phase occlusion culling, texture streaming within a fixed budget |
| **Image** | Built-in temporal upscaler, dynamic resolution, HDR, motion blur, depth of field, picture filters, full-screen effects written by the game |
| **Pacing** | Low latency mode (29 to 11 ms from input to screen when the GPU is the limit, 50 to 11 ms with vertical sync, RTX 3060 Ti), frame limit, and frame generation without a vendor library |
| **NVIDIA** | Optional DLSS Super Resolution, DLAA and Ray Reconstruction, and an experimental neural pass (Windows only, libraries not included) |
| **Any vendor** | Optional FSR 3.1 and XeSS upscaling, switched at run time (feature `upscalers`, Windows only, `tools/setup-upscalers.sh` fetches the libraries) |
| **Views** | VR, split screen, orthographic maps and camera pictures on materials |
| **2D** | Sprites, shapes and sharp text at any size, also in Arabic, Hindi and other joined scripts. 10 000 sprites take 0.14 ms on an RTX 3060 Ti |
| **Interface** | Buttons, sliders, lists, text fields and questions for menus, the same with OpenGL and Vulkan, for mouse, keyboard and gamepad. A settings page takes less than 0.03 ms of CPU time |

A card with mesh shaders but no ray tracing draws open worlds with the main renderer, with shadow maps in place of rays. For everything else without ray tracing, simpler raster renderers draw the same scenes on **OpenGL 3.3 / ES 3.0** and **Metal**. A game can give materials its own shaders, and one text serves OpenGL and ray tracing. The OpenGL renderer also runs in **browsers** as WebAssembly on WebGL 2. It also builds as an Android package, tested in the emulator only.

### Engine

| | |
|---|---|
| **ECS and jobs** | Archetype chunks, change detection, plain functions as systems, work stealing |
| **Physics** | Rigid bodies on top of Rapier, thousands of them on several cores with the same result on each (5000 moving boxes in 3.8 ms on four), vehicles with springs and tyres, walls, glass and crates that break into pieces, soft bodies and metal that keeps its dents, water that pours, fills vessels and carries things, buoyancy, ropes that carry, touch each other, tear and are cut, hinges, sliders, springs and motors that hold, stop and break, a walking capsule, deterministic cloth |
| **Animation** | glTF skeletons and morph targets on the GPU, smooth states, gaits that follow the speed without sliding feet, motion matching, layers, root motion, inverse kinematics for limbs, feet and gaze, spring bones, retargeting, ragdolls with muscles, compressed clips, cutscenes that can be scrubbed, lips that follow the sound of speech. Crowds of thousands that share poses and coarser bodies with distance |
| **Navigation** | Walkable ground from collision meshes in tiles that can be rebuilt while the game runs, ways with jumps and costly areas, crowds that avoid each other and gather, sight, patrol, flight and search |
| **Large worlds** | Exact places at any distance and an origin that moves without a visible jump, for physics, cloth, sound and the Vulkan and OpenGL renderers. Planets, moons, rings and suns at true size and distance, and landing from orbit to the ground without a loading screen, with shadows of mountains and the gravity of each body |
| **Open worlds** | Ground, roads along curves and plants by rules come in tiles around the eye, made on threads within fixed memory. 10 km at 120 m/s through woods with 60 000 things: no frame above 10 ms on an RTX 3060 Ti |
| **Virtual textures** | Of very large textures only the parts and the detail in view are in memory, paged by the graphics card itself. 383 MB of textures in a pool of 32 MB, of which four views need 16 MB |
| **Virtual geometry** | Models of any size show as much detail as the picture can, from disk, in fixed memory, for rays and for OpenGL. 232 stones with 1 billion triangles, at most 4 million of them in memory: 5.3 ms a frame on an RTX 3060 Ti at 1280x720 |
| **Baked light** | Bounced light for OpenGL and phones, prepared in seconds and kept to its room. It follows the hour, the clouds and the night without a new bake. A scene with two rooms goes from 0.31 to 0.47 ms a frame on an RTX 3060 Ti |
| **Multiplayer** | A server decides, the own player reacts at once and is corrected. Two programs stay in step at 100 ms each way and 5 % loss. Snapshots send only what changed, 50 KB/s for 301 things. For duels, rollback without a server: both guess the other's keys and step again when wrong, 2.9 KB/s. Lockstep too. Packets can be encrypted, with the Noise protocol. Players meet by a room code or in the local network, and a small broker finds the direct way through their routers |
| **Assets** | glTF import, texture compression, mesh simplification, disk cache |
| **Input** | Keyboard, mouse, touch and up to four gamepads. Actions with keys and buttons that players choose themselves |
| **Saves and languages** | Save slots that survive a power cut and old versions, also in browsers. Translations with the plural forms and numbers of each language |
| **Crash reports** | When a game falls, it leaves a text with cause, stack, graphics card and the last lines of the log. The name of the user is taken out, nothing is sent by itself |
| **Digging** | Ground with caves that is dug, filled and painted with balls, capsules and boxes, tells how much of what was moved, carries bodies, ropes and cloth, and saves only what changed. Kinds blend into each other, far ground gets coarser, and what is cut off falls as a body |
| **Voice chat** | Players hear each other in the world, with walls and distance. Opus at 24 kbit/s only while somebody speaks, push to talk, lost packets are hidden from the ear |
| **Audio and video** | Low-latency output, clips and procedural sound. AV1 video on screens in the world and in the interface. Up to hundreds of sounds around the head for headphones and VR, with Doppler shift, dull behind walls, heard from open doors, echo by size and material of the room |
| **VR** | OpenXR with controllers and haptics. The second eye adds about 60 % to the frame, foveation is optional |
| **Tools** | Hot reload of code and shaders, debug drawing, spatial queries, MCP server |

## Gallery

| | |
|:---:|:---:|
| <img src="docs/media/winter-pier.jpg" alt="Northern lights over a snowy pier"> | <img src="docs/media/winter-street.jpg" alt="Snowy street at night under northern lights"> |
| Northern lights, snow and dark water | Snow cover, wheel tracks and lamp light |
| <img src="docs/media/harbor.jpg" alt="Pier over clear water"> | <img src="docs/media/islet.jpg" alt="House on a small island at dawn"> |
| Refraction down to the sea bed | FFT waves and traced reflections |
| <img src="docs/media/night.jpg" alt="Wet street at night"> | <img src="docs/media/window.jpg" alt="Lit windows at night"> |
| Lamp light and puddles | Real rooms behind the windows |
| <img src="docs/media/village.jpg" alt="Houses from above in low sun"> | <img src="docs/media/pier.jpg" alt="Pier and boats at sunset"> |
| Low sun, volumetric fog and long shadows | Warm light on water and rock |

Real-time renderer at 1080p, Ultra preset, with DLAA, Ray Reconstruction and the experimental neural pass. The scene is a demo project that is not published yet.

<div align="center">

<img src="docs/media/faces.jpg" alt="Eleven close pictures of three human faces, most of them smiling, in different light" width="100%">

**Faces.** Skin with pores, tears and sweat, eyes with a real cornea, and hair, lashes and brows from single strands

<img src="docs/media/vr-lab.jpg" alt="Six rooms of a VR test project: mirrors, physics, glass, particles, light and weather" width="100%">

**VR lab.** Traced mirrors, cloth and physics, tinted and frosted glass, particles, coloured lamps and weather

</div>

Both are demo projects that are not published yet. The faces run on a development version of the engine. The VR pictures are taken without a headset, all but the particles with the path tracer. Head scans: Digital Emily 2.1 by USC Institute for Creative Technologies and the Wikihuman project, 3D Scan Store, and Ten24.

## Performance

Demo scene with 64 000 instances and 1.5 billion instanced triangles on an **RTX 3060 Ti**, default settings, DLSS off:

| Time of day | Median frame | 99th percentile | Slowest frame |
|---|---:|---:|---:|
| Morning | 10.7 ms | 12.4 ms | 12.5 ms |
| Noon | 11.9 ms | 13.5 ms | 13.6 ms |
| Sunset | 10.8 ms | 12.7 ms | 13.3 ms |
| Night | 12.8 ms | 14.5 ms | 14.8 ms |

The output is 1920x1080, traced at about 864x488 and upscaled by the engine. The scene uses 1.8 GB of VRAM.

The Metal renderer takes 4 to 7 ms a frame at 1280x720 on a MacBook Pro 16 with a Radeon Pro 5300M, in its own `village` example.

## Getting started

**You need**
- Windows 10 or 11, or Linux with X11 or Wayland, x64
- A GPU and driver with Vulkan ray query support
- Rust stable and Python 3.11+
- On Windows: the MSVC toolchain and Git Bash
- On Ubuntu: `build-essential pkg-config libasound2-dev libudev-dev libxkbcommon-x11-0 curl xz-utils git python3`
- On Fedora: `gcc gcc-c++ pkgconf-pkg-config alsa-lib-devel systemd-devel`

```bash
git clone https://github.com/PasterLak/Thrust-Engine.git
cd Thrust-Engine
bash tools/setup-sdk.sh
bash tools/doctor.sh
cargo run --release -p thrust-render --example lamps
```

`setup-sdk.sh` puts the Vulkan SDK with the Slang compiler into `third_party/`, and `doctor.sh` lists anything that is still missing. The example draws ray-traced scenes without a window and saves them as pictures in `.cache/lamps`.

On a Mac only the raster renderers run. They need nothing but Rust and the command line tools of Xcode:

```bash
cargo run --release -p thrust-metal --example metal_window
```

For browsers, `web.sh` builds an example and serves it on `http://localhost:8080`. It needs the Rust target `wasm32-unknown-unknown`, `wasm-bindgen`, `wasm-opt`, `brotli` and Node.js ([web](specs/041-web.md)):

```bash
bash tools/web.sh browser
```

To let an AI agent control a running project, add the MCP server and ask the agent to start `cargo run -p thrust-mcp --example arena`:

```bash
cargo build --release -p thrust-mcp
claude mcp add thrust -- "$PWD/target/release/thrust-mcp"
```

More: [platforms](specs/007-platform-and-plugins.md) · [agent tooling](specs/006-agent-tooling.md)

## Architecture

Small crates in layers. A crate depends only on the layers below it.

<details>
<summary><b>All crates</b></summary>

| Crate | Role |
|---|---|
| `thrust-mcp` | Program that offers a running project as MCP tools |
| `thrust-reload` | Reloads project code while it runs, development only |
| `thrust-agent` | Observe, control, save and replay a project |
| `thrust-render` | Ray-traced renderer, shaders, settings |
| `thrust-xr` | Headsets through OpenXR: session, eyes, controllers and hands, for Vulkan and for the OpenGL renderer, and a simulated head for tests |
| `thrust-gl` | Simple raster renderer for OpenGL 3.3 and ES 3.0, takes the same scenes. Particles, decals and glass, and by choice lamp shadows, mirrors and reflections of objects. `Painter` draws rectangles and text for ordinary programs |
| `thrust-metal` | The same raster renderer and `Painter` for Macs on Metal |
| `thrust-raster` | What both raster renderers share: culling, lamps, sky, meshes, order of the passes, shader formulas |
| `thrust-gl-kit` | OpenGL 3.3 building blocks for games with their own shaders: buffers, bloom, vector text, automatic render scale |
| `thrust-navigation` | Walkable ground, ways, crowds and simple behaviour for characters moved by the computer |
| `thrust-net` | Multiplayer over UDP: snapshots, prediction, correction, rollback, lockstep, messages, and a simulated bad network for tests |
| `thrust-graph` | Render graph: pass order, barriers and shared memory |
| `thrust-physics` | Rigid bodies, ragdolls and cloth, headless |
| `thrust-animation` | Skeleton poses: clips, players, inverse kinematics, spring bones, crowds, headless |
| `thrust-character` | Third-person person: movement, camera, live animation, falling and getting up, gravity in any direction, a mannequin made by code |
| `thrust-scene` | Scene description, camera and weather, shared by the renderers |
| `thrust-asset` | Models, animated rigs, textures, simplification, cache |
| `thrust-gpu` | The only crate that touches Vulkan |
| `thrust-ngx-relay` | Small helper library for NVIDIA NGX |
| `thrust-reflect` | Type data for reading, changing and saving components |
| `thrust-shader` | Slang compilation and shader cache |
| `thrust-platform` | Window, keyboard, mouse and gamepad input, OpenGL contexts, Metal layers, default icon and other OS calls |
| `thrust-audio` | Sound output, clips and synthesis. Sound around the head, dull behind walls, heard from open doors, with the echo of the room, for hundreds of sounds. Music from Ogg, MP3 and FLAC with seamless loops, layers and changes on the bar |
| `thrust-text` | Order, joining and fallback fonts for the scripts of the world. Translations with plural forms |
| `thrust-ui` | Widgets for menus, without a renderer or a window |
| `thrust-voxel` | Ground of voxels: digging, smooth meshes by chunk with levels, loose pieces, saving |
| `thrust-video` | AV1 clips for screens and the interface, decoded on a thread of their own |
| `thrust-ecs` | World, queries, commands and system schedule, headless |
| `thrust-spatial` | Spatial data structures |
| `thrust-jobs` | Work-stealing job system |
| `thrust-core` | Errors, events, hashing, random numbers, parallel helpers |

</details>

The full design is in [`specs/`](specs/INDEX.md), and the reasons behind it are in [`decisions.md`](specs/decisions.md).

## Roadmap

Still open:

- [ ] Linux on real GPUs. It builds, passes its tests and opens windows, but has only run on a software driver
- [ ] Metal on Apple GPUs. Tested on one Intel Mac so far
- [ ] OpenGL renderer on old PCs and phones. Android packages build with `bash tools/android.sh build thrust-gl phone` and run in the emulator, a real phone is still missing
- [ ] More for browsers: WebGPU, phones and Safari
- [ ] A longer VR test while worn. The session starts on a Quest 3 over Link
- [ ] Multiplayer between real homes. So far tested on one PC and with simulated networks and routers

Milestones and their exit checks are in [`plan/ROADMAP.md`](plan/ROADMAP.md).

## Contributing

Read [`AGENTS.md`](AGENTS.md) first. It holds the rules for people and AI agents alike. `bash tools/help.sh` lists the scripts, and `check.sh` and `test.sh` must pass before a change reaches `main`.

## License

[MIT](LICENSE). Third-party SDKs keep their own licenses.
