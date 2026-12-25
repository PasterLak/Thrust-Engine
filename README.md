<div align="center">

<img src="docs/media/logo.svg" alt="Thrust Engine logo" width="160">

# Thrust Engine

**A code-only, ray-traced engine framework in Rust and Vulkan.**
*Games, apps and simulations. No editor, just code.*

![Rust](https://img.shields.io/badge/Rust-2024_edition-F0401F?style=for-the-badge&logo=rust&logoColor=white)
![Vulkan](https://img.shields.io/badge/Vulkan-ray_queries-AC162C?style=for-the-badge&logo=vulkan&logoColor=white)
![Slang](https://img.shields.io/badge/Shaders-Slang-2F6BFF?style=for-the-badge)
![Platform](https://img.shields.io/badge/Windows_%7C_Linux_%7C_macOS-x64-0B7BD1?style=for-the-badge)
![License](https://img.shields.io/badge/License-MIT-3BA55D?style=for-the-badge)

<img src="docs/media/hero.jpg" alt="A Norwegian village by a fjord at sunset, seen through spruce branches" width="100%">

[Highlights](#highlights) · [Graphics](#graphics) · [Performance](#performance) · [Getting started](#getting-started) · [Architecture](#architecture) · [Roadmap](#roadmap)

</div>

> [!NOTE]
> Thrust Engine is at an early stage. The ray-traced renderer, physics, audio and asset pipeline work today. The API still changes, and the [roadmap](#roadmap) shows what is not written yet.

## Highlights

| | |
|---|---|
| ⚡ **Built for speed** | CPU time, GPU time and memory drive every design choice. Caches and buffers have fixed limits, and the steady-state frame aims for zero heap allocations. |
| 🔦 **Ray tracing first** | Shadows, reflections, bounce light and refraction use inline ray queries in compute shaders. |
| 🧩 **Code only** | No editor and no hidden project state. A project is a normal Rust crate that is easy to diff, review and automate. |
| 🤖 **Friendly to AI agents** | Short specs, one task list and quiet scripts let people and coding agents work side by side. |
| 🧪 **Judged against ground truth** | A built-in path tracer shows what the real-time picture should look like. |
| 🖥️ **Headless simulation** | Physics never touches the window, GPU or audio, so it also runs on a server or in a test. |

## Gallery

All pictures are 1080p captures of ThrustVillage, the engine's demo scene. The one at the top uses DLSS and the experimental neural pass, and the first four below use the built-in renderer. The last two are screenshots taken by hand in the running demo.

| | |
|:---:|:---:|
| <img src="docs/media/harbor.jpg" alt="Harbor with clear water"> | <img src="docs/media/islet.jpg" alt="House on a small island"> |
| Refracted water, caustics and cloth flags | FFT waves and traced reflections |
| <img src="docs/media/night.jpg" alt="Village street at night"> | <img src="docs/media/window.jpg" alt="Lit windows at night"> |
| Lamp light and puddles at night | Real rooms behind the windows |
| <img src="docs/media/village.jpg" alt="Village from above in low sun and fog"> | <img src="docs/media/pier.jpg" alt="Wooden pier with boats below a mountain"> |
| Low sun, volumetric fog and long shadows | Pier, clear water and mountains in warm light |

## Graphics

### 💡 Light
- Ray-traced sun and lamp shadows, reflections, contact occlusion and global illumination
- **ReSTIR**-style reservoir resampling for bounce and lamp light
- A **radiance cache** as a cheaper tier of bounced light for weaker GPUs
- Baked light volumes for interiors, combined with live sun, lamps and mirrors
- Volumetric light and fog, and light that shines through leaves, cloth and wax
- Progressive **path-traced photo mode** with a noise filter that fades out as samples add up

### 🌊 Water and weather
- **FFT ocean** in three wave tiles, with foam, caustics and depth-based absorption
- Refraction down to the real sea bed, and soft wet shorelines
- Wakes and rings from hulls, piles, buoys and feet
- Smoke, fire and sparks that show in the water, smoke that casts shadows, and a rainbow opposite the sun
- Snow that covers the scene, glitters in the sun and keeps footprints, snowfall and northern lights, and an autumn that turns leaves and drops them
- Lit smoke, steam, dust and fire from one kind of **volume emitter**, described only by numbers
- Rain, puddles with rings, drops running down windows, splashes from steps and falling objects
- Ray-marched clouds with multiple scattering, a sun halo and iridescent edges
- One wind direction shared by waves, grass, trees, rain, clouds and flags

### 🌿 World
- Quadtree terrain with the level of detail chosen on the GPU
- Grass that bends underfoot, footprints and wet tracks
- Roads, gravel and terrain blended by height and noise, without visible repeats
- Windows that open into **real geometry**, not a flat picture
- Texture streaming within a fixed memory budget

### ⚙️ Frame
- **Render graph** that orders passes, places barriers and lets short-lived images share memory
- **GPU-driven raster** with mesh shaders and two-phase occlusion culling for large triangles, while rays find the dense rest. It switches itself on at high internal resolution, where it is faster. The image matches full ray tracing except for single edge pixels
- Works without mesh shaders too: every primary ray is then traced

### 🎞️ Image
- Built-in temporal upscaler with dynamic resolution
- Optional **NVIDIA DLSS** Super Resolution, DLAA and **Ray Reconstruction**, switchable at run time (Windows only)
- Experimental NVIDIA neural rendering pass
- HDR output, motion blur, depth of field, RCAS sharpening and up to 16x anisotropic filtering
- Nine picture filters, from Natural and Cinematic to Noir

NVIDIA libraries are not part of this repository. Without them the engine uses its own upscaler.

## Beyond rendering

| Area | What it does |
|---|---|
| **ECS** | Archetype chunks, sparse components, change detection, families and command buffers. Systems are plain functions, and a missing order between conflicting systems is an error |
| **Jobs** | Work stealing, parallel loops and job graphs that do not allocate while they run |
| **Lamps** | Point, spot with cookies, rectangle and IES profile lamps, by day and by night, and glowing meshes that light the scene. 1000 lamps cost 1.6 times the frame time of 10 |
| **Particles** | Sparks, debris, magic and tracers on the GPU from a fixed pool. They bounce off the real scene, and an empty pool costs nothing |
| **Glass** | Clear, tinted, frosted and solid glass that bends light, checked against the path tracer. It throws coloured shadows and gathers the sun into bright spots |
| **Skin** | Light that spreads under the skin and shines red through thin parts, pores, lines and folds that bend with the body, checked against the path tracer |
| **Hair and fur** | Real strands grown on any mesh, with highlights that follow the strand and light that passes through, checked against the path tracer |
| **Material layers** | Lacquer over paint, wood or metal, the soft edge of velvet and the stretched highlights of brushed metal, checked against the path tracer |
| **Environment maps** | A Radiance HDR panorama in place of the sky lights the scene and shows in reflections. Its sun is found by itself and casts sharp shadows |
| **Panes** | Split screen, a map with an orthographic lens and camera pictures on materials: up to four views in one frame, each with its own size |
| **2D drawing** | Sprites, round boxes, lines and text over the picture, drawn on the GPU. Text comes from the curves of the font and is sharp at any size, 10 000 sprites take 0.14 ms on an RTX 3060 Ti |
| **Decals** | Up to 1024 painted boxes with color, roughness and normals, visible in reflections too, added and removed at run time |
| **Dynamic scene** | Meshes, materials, lamps and instances are added and removed while the program runs, inside a fixed memory limit and without a stall |
| **Animation** | glTF skeletons, morph targets and clips. Poses are blended headless, vertices are deformed on the GPU, and a character at rest costs nothing |
| **Physics** | Rigid bodies on top of Rapier, buoyancy, a walking capsule and a deterministic cloth solver whose cloth drapes over things, catches them and can be held |
| **Spatial queries** | BVH, dynamic tree and k-d tree for ray, range and frustum queries |
| **Assets** | glTF models, texture compression, mesh simplification and a disk cache |
| **Input** | Keyboard, mouse and up to four gamepads with hot plugging and vibration (evdev on Linux, XInput and `gilrs` on Windows, so PlayStation and Switch pads work too, GameController without vibration on macOS and iOS), and touch with up to ten fingers. One table per game state maps buttons to keys. |
| **Audio** | Low-latency output, WAV clips and procedural sound |
| **Hot reload** | Edited project code and shaders go live in a running program and the world keeps its state. A shipped build links everything statically |
| **VR** | Ray traced, or with the OpenGL renderer for weaker PCs (tried with a simulated headset only). Two eyes in one frame that share all world updates and the light both can see, at 1.6 times the cost of one, with optional foveation. Sharp windows and signs in the world, held and thrown bodies. The OpenXR session with poses, controllers and haptics starts on a Quest 3 over Link, a longer test while worn is still open. |
| **Debug drawing** | Lines, arrows, axes, boxes and spheres over the finished picture, without cost when unused |
| **Agent tooling** | An AI agent or a test reads, changes, steps, saves, replays and compares a running project through seven MCP tools |

## Performance

ThrustVillage on an **RTX 3060 Ti**, 1920x1080 output, default settings, DLSS off:

| Time of day | Median frame | 99th percentile | Slowest frame |
|---|---:|---:|---:|
| Morning | 11.4 ms | 13.6 ms | 14.1 ms |
| Noon | 11.3 ms | 13.7 ms | 14.5 ms |
| Sunset | 11.2 ms | 14.4 ms | 15.7 ms |
| Night | 11.4 ms | 13.7 ms | 14.0 ms |

The scene holds about 56 000 instances and 1.4 billion instanced triangles, and uses about 1.3 GB of VRAM. Dynamic resolution aims for 12.5 ms, so rays are traced at roughly 850x480 here and upscaled to 1080p. The gallery uses the Ultra preset at full resolution, which takes about 18 to 40 ms a frame.

The Metal renderer on a **MacBook Pro 16** (i7-9750H, Radeon Pro 5300M), example `village` at 1280x720 with 4 samples, mean time until the GPU is done:

| View | Whole frame | GPU |
|---|---:|---:|
| Street | 6.2 ms | 4.4 ms |
| Shore | 4.1 ms | 2.5 ms |
| Night | 7.0 ms | 5.2 ms |

## Getting started

**You need**
- Windows 10 or 11, or Linux with X11 or Wayland, x64
- A GPU and driver with Vulkan ray query support
- Rust stable and Python 3.11+
- On Windows: the MSVC toolchain and Git Bash
- On Ubuntu: `build-essential pkg-config libasound2-dev libudev-dev libxkbcommon-x11-0 curl xz-utils git python3`

```bash
git clone https://github.com/PasterLak/Thrust-Engine.git
cd Thrust-Engine
bash tools/setup-sdk.sh
bash tools/doctor.sh
bash tools/check.sh
bash tools/test.sh
```

On a Mac only the raster renderers run, and they need nothing but Rust and the command line tools of Xcode:

```bash
cargo run --release -p thrust-metal --example metal_window
```

`setup-sdk.sh` puts the Vulkan SDK with the Slang compiler into `third_party/`. `doctor.sh` lists anything that is still missing. The demo scene is a separate project and is not published yet.

> [!NOTE]
> Windows is the main system. On Linux the engine builds, passes its tests and opens windows, but so far it has only run on Mesa's software driver, not on a real GPU. Details are in [`specs/007-platform-and-plugins.md`](specs/007-platform-and-plugins.md).

## Agent tooling

A project that adds `thrust-agent` can be observed and controlled while it runs, with or without a window. Answers are short text by default, and pictures come only on request.

```bash
cargo build --release -p thrust-mcp
claude mcp add thrust -- "$PWD/target/release/thrust-mcp"
```

Then ask the agent to start `cargo run -p thrust-mcp --example arena` in this folder. That headless sample needs no GPU. The commands and the setup of an own project are in [`specs/006-agent-tooling.md`](specs/006-agent-tooling.md).

## Architecture

Small crates in layers. A crate depends only on the layers below it.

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
| `thrust-graph` | Render graph: pass order, barriers and shared memory |
| `thrust-physics` | Rigid bodies and cloth, headless |
| `thrust-animation` | Skeleton poses: clips, blending and matrices, headless |
| `thrust-scene` | Scene description, camera and weather, shared by the renderers |
| `thrust-asset` | Models, animated rigs, textures, simplification, cache |
| `thrust-gpu` | The only crate that touches Vulkan |
| `thrust-ngx-relay` | Small helper library for NVIDIA NGX |
| `thrust-reflect` | Type data for reading, changing and saving components |
| `thrust-shader` | Slang compilation and shader cache |
| `thrust-platform` | Window, keyboard, mouse and gamepad input, OpenGL contexts, Metal layers, default icon and other OS calls |
| `thrust-audio` | Sound output, clips and synthesis |
| `thrust-ecs` | World, queries, commands and system schedule, headless |
| `thrust-spatial` | Spatial data structures |
| `thrust-jobs` | Work-stealing job system |
| `thrust-core` | Errors, events, hashing, random numbers, parallel helpers |

The full design is in [`specs/`](specs/INDEX.md), and the reasons behind it are in [`decisions.md`](specs/decisions.md).

## Roadmap

- [x] Ray-traced renderer with a reference path tracer
- [x] DLSS Super Resolution and Ray Reconstruction
- [x] Physics, cloth, audio and spatial queries
- [x] ECS and job system
- [x] Render graph and GPU-driven raster path
- [x] Agent tooling: observe and control a running project
- [x] Hot reload of project code and shaders
- [x] Linux: builds, passes tests and opens windows
- [x] Second renderer for OpenGL 3.3 and ES 3.0, tested on one Windows PC
- [x] Raster renderer on Metal, tested on one Intel Mac
- [ ] Metal on Apple GPUs
- [ ] OpenGL renderer on old PCs and phones
- [ ] Linux on real GPUs
- [x] Stereo rendering for VR
- [x] VR tested in a headset
- [ ] Multiplayer

Milestones and their exit checks are in [`plan/ROADMAP.md`](plan/ROADMAP.md).

## Contributing

Read [`AGENTS.md`](AGENTS.md) first. It holds the rules for people and AI agents alike. `bash tools/help.sh` lists the scripts, and `check.sh` and `test.sh` must pass before a change reaches `main`.

## License

[MIT](LICENSE). Third-party SDKs keep their own licenses.
