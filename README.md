<div align="center">

<img src="docs/media/logo.svg" alt="Thrust Engine logo" width="160">

# Thrust Engine

**A ray-traced engine in Rust and Vulkan, made for code and AI agents first.**
*For games, apps and simulations.*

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

- 🔦 **Ray tracing first.** Shadows, reflections, bounce light and refraction are traced. A built-in path tracer shows what the picture should look like.
- ⚡ **Built for speed.** GPU-driven, with fixed memory limits and a steady frame that aims for zero heap allocations.
- 🧩 **Code first.** A project is a normal Rust crate: easy to diff, review and automate.
- 🤖 **Made for AI agents.** An agent or a test can read, change, step and replay a running project through MCP. A failed scenario leaves a recording, its last state and a picture.
- 🖥️ **Headless when needed.** Physics, animation and ECS run without a window, GPU or audio.
- 🎛️ **An editor if you want one.** [Thrust Editor](https://github.com/PasterLak/Thrust-Engine-Editor) is a separate program built on the engine. The engine never needs it.

## Features

### Picture

- **Light:** ray-traced shadows, reflections and global illumination, volumetric fog, thousands of lamps, baked light for weaker devices
- **Materials:** skin, sweat, eyes, strand hair that swings, fur, lacquer, velvet, metal, tinted and frosted glass with caustics
- **Nature:** FFT ocean, ray-marched clouds, rain, snow, northern lights, seasons, grass and footprints
- **Effects:** particles that cast shadows, light the scene and leave trails, lit smoke, fire and explosions simulated as gas, decals
- **Large scenes:** mesh shaders, occlusion culling, virtual textures and virtual geometry in fixed memory
- **Output:** built-in upscaler, frame generation, low latency mode, HDR, motion blur, depth of field, path-traced stills
- **Scanned places:** Gaussian splats from PLY and SPLAT files inside of ordinary scenes, in the OpenGL renderer
- **2D and interface:** sprites, shapes, sharp text in the scripts of the world, widgets for mouse, touch, keyboard and gamepad, called directly or kept as a tree, with themes, pictures, inventories, windows, tables, graphs, touch controls, menus read from text files and a layout check for 28 screens

### Simulation and engine

- **Physics:** rigid bodies on Rapier, joints and motors, vehicles, ropes, cloth, soft bodies, pouring water, things that float on the waves of the sea, things that break, collision layers and zones that notice who enters
- **Animation:** glTF rigs, motion matching, inverse kinematics, ragdolls with muscles, faces that follow speech, crowds, cutscenes
- **Worlds:** streamed open worlds, ground that can be dug, planets at true size with landings from orbit
- **Rules:** quests, dialogues and decisions as readable facts and rules, reloaded while the game runs
- **Minds:** what characters do next as a short text, 10 000 of them in 0.22 ms
- **Patterns:** new maps of any size that look like a small drawn one
- **Navigation:** walkable ground rebuilt while the game runs, crowds, sight, patrol and search
- **Multiplayer:** server with prediction for 200 players, replays, rollback, lockstep, encryption, room codes, voice chat
- **Sound and video:** sound around the head with walls and echo, layered music, AV1 video, pictures of cameras on screens in the world
- **Updates and mods:** signed updates of packs that hold only what changed, mods as WebAssembly without files and network, with limits of work and memory
- **VR:** OpenXR with controllers, haptics and optional foveation
- **Core:** optional main loop with fixed steps, archetype ECS, work-stealing jobs, asset cache, hot reload, saves that still load after types change, also of falling and jointed bodies, translations, crash reports

### Where it runs

| Renderer | For |
|---|---|
| **Vulkan** | Windows and Linux with ray tracing. Cards with mesh shaders but no ray tracing draw open worlds with virtual shadow maps and bounced light from the screen |
| **OpenGL 3.3 / ES 3.0** | Older PCs, browsers through WebGL 2, and Android, so far tested only in the emulator |
| **WebGPU** | Browsers that have it, with WebGL 2 for the others |
| **Metal** | Macs, tested on one Intel Mac |

The OpenGL, Metal and WebGPU renderers are simpler and draw the same scenes. All have HDRI skies, ambient occlusion, soft shadows, light shafts, motion blur, subsurface scattering, Gaussian splats and, except WebGPU, own surface shaders, and what is not needed can be turned off. On Windows, DLSS with Ray Reconstruction, FSR 3.1 and XeSS are optional, and their libraries are not included.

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

Demo scene with 64 000 instances and 1.5 billion instanced triangles on an **RTX 3060 Ti**. Output 1920x1080, traced at about 864x488 and upscaled by the engine, DLSS off, 1.8 GB of VRAM:

| Time of day | Median frame | 99th percentile | Slowest frame |
|---|---:|---:|---:|
| Morning | 10.7 ms | 12.4 ms | 12.5 ms |
| Noon | 11.9 ms | 13.5 ms | 13.6 ms |
| Sunset | 10.8 ms | 12.7 ms | 13.3 ms |
| Night | 12.8 ms | 14.5 ms | 14.8 ms |

<details>
<summary><b>More measurements</b></summary>

On the RTX 3060 Ti PC, unless a row says otherwise:

| What | Result |
|---|---|
| 1000 lamps | 1.6 times the frame time of 10 lamps |
| 232 stones with 1 billion triangles, at most 4 million in memory | 5.3 ms a frame at 1280x720 |
| 383 MB of virtual textures | pool of 32 MB, four views need 16 MB |
| Open world, 10 km at 120 m/s, 60 000 things | no frame above 10 ms |
| Baked light in a scene with two rooms, OpenGL | 0.31 to 0.47 ms a frame |
| 10 000 sprites | 0.14 ms |
| Input to screen, low latency mode | 29 to 11 ms when the GPU is the limit, 50 to 11 ms with vertical sync |
| 5000 moving boxes on four cores | 3.8 ms a step |
| Second eye in VR | about 60 % more frame time |
| Multiplayer snapshots for 301 things | 50 KB/s |
| Metal `village` example, Radeon Pro 5300M, 1280x720 | 4 to 7 ms a frame |

</details>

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

`kickabout` is a small complete game on `thrust-app`, with ECS, physics, sound, menu and saves. `--own-loop` runs the same game with a loop written by hand ([app layer](specs/076-app.md)):

```bash
cargo run --release -p thrust-app --example kickabout
```

On a Mac only the raster renderers run. They need nothing but Rust and the command line tools of Xcode:

```bash
cargo run --release -p thrust-metal --example metal_window
```

For browsers, `web.sh` builds an example and serves it on `http://localhost:8080`. It needs the Rust target `wasm32-unknown-unknown`, `wasm-bindgen`, `wasm-opt`, `brotli` and Node.js, and for WebGPU `slangc` of the Vulkan SDK ([web](specs/041-web.md)):

```bash
bash tools/web.sh browser
bash tools/web.sh webgpu_street
```

`pack.sh` packs a game with its assets, icon, version and the licences of its parts into one file for players. Windows packages can also be built on Linux with MinGW ([packing](specs/070-packing.md)):

```bash
bash tools/pack.sh <package> <program> --assets <folder> --icon <file.png>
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

| Area | Crates |
|---|---|
| **Pictures** | `thrust-render` ray-traced renderer · `thrust-gl` OpenGL · `thrust-metal` Metal · `thrust-webgpu` WebGPU · `thrust-raster` what those three share · `thrust-gl-kit` OpenGL building blocks · `thrust-graph` render graph · `thrust-gpu` Vulkan · `thrust-shader` Slang and shader cache · `thrust-ngx-relay` helper for NVIDIA NGX |
| **Simulation** | `thrust-physics` bodies and cloth · `thrust-animation` skeletons · `thrust-character` third-person character · `thrust-navigation` ways and crowds · `thrust-voxel` ground that is dug |
| **Content** | `thrust-scene` scene description · `thrust-asset` models and textures · `thrust-audio` sound and music · `thrust-mods` mods in a sandbox · `thrust-video` AV1 clips · `thrust-text` scripts and translations · `thrust-ui` widgets |
| **Devices and network** | `thrust-platform` windows and input · `thrust-xr` headsets · `thrust-net` multiplayer |
| **Foundation** | `thrust-app` optional main loop, with and without a window · `thrust-world` entities shown by any renderer · `thrust-ecs` world and systems · `thrust-jobs` job system · `thrust-spatial` spatial structures · `thrust-rules` facts and rules as text for quests and decisions · `thrust-minds` behaviour as text · `thrust-patterns` maps by sample · `thrust-reflect` type data · `thrust-core` errors, events, random numbers |
| **Development** | `thrust-agent` observe, control, replay · `thrust-mcp` the same as MCP tools · `thrust-reload` hot reload |

</details>

The full design is in [`specs/`](specs/INDEX.md), and the reasons behind it are in [`decisions.md`](specs/decisions.md).

## Roadmap

Still open:

- [ ] Linux on real GPUs. It builds, passes its tests and opens windows, but has only run on a software driver
- [ ] Metal on Apple GPUs. Tested on one Intel Mac so far
- [ ] OpenGL renderer on old PCs and phones. Android packages build with `bash tools/android.sh build thrust-gl phone` and run in the emulator, a real phone is still missing
- [ ] Packed games on Windows and Android. The Linux package was started in a clean sandbox, the Windows one was only built, on Linux
- [ ] More for browsers: a test on phones and in Safari
- [ ] A longer VR test while worn. The session starts on a Quest 3 over Link
- [ ] Multiplayer between real homes. So far tested on one PC and with simulated networks and routers

Milestones and their exit checks are in [`plan/ROADMAP.md`](plan/ROADMAP.md).

## Contributing

Read [`AGENTS.md`](AGENTS.md) first. It holds the rules for people and AI agents alike. `bash tools/help.sh` lists the scripts, and `check.sh` and `test.sh` must pass before a change reaches `main`. `bench.sh` tells what became slower or needs more memory.

## License

[MIT](LICENSE). Third-party SDKs keep their own licenses.
