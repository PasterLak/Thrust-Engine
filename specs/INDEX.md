# Specs

| Id | File | Read it when working on |
|---|---|---|
| 000 | 000-vision.md | goals, scope, non-goals |
| 001 | 001-architecture.md | crates, layers, patterns, extension, frame flow |
| 002 | 002-gpu.md | Vulkan device, memory, bindless, pipelines, shaders |
| 003 | 003-render-graph.md | passes, barriers, transient resources, async compute |
| 004 | 004-rendering.md | GPU-driven raster, ray tracing, DLSS, upscaling |
| 005 | 005-ecs-and-jobs.md | world, queries, scheduling, threading, determinism |
| 006 | 006-agent-tooling.md | headless runs, observation, control, MCP, scenarios |
| 007 | 007-platform-and-plugins.md | OS layer, plugins, DLL hot reload |
| 008 | 008-assets.md | import, cooking, streaming |
| 009 | 009-quality.md | budgets, memory rules, tests, benchmarks, code style |
| 010 | 010-headless-and-networking.md | dedicated server, headless runs, multiplayer |
| 011 | 011-project-profiles.md | voxel, shooter, strategy, VR, application needs |
| 012 | 012-spatial.md | octree, BVH, spatial hash, k-d tree, broad phase |
| 013 | 013-living-scene.md | terrain detail, cloth, water, settings, DLSS and neural rendering |
| 014 | 014-studio.md | plain backgrounds, unlit and special materials, drifting dots, extra keys |
| 017 | 017-animation.md | skeletons, morph targets, players, inverse kinematics, ragdolls, GPU skinning, compressed clips, crowds |
| 018 | 018-dynamic-scene.md | adding and removing meshes, materials and instances at run time |
| 019 | 019-lamps.md | point, spot, panel and profile lamps, shining meshes, lamp tree |
| 020 | 020-particles.md | GPU particles: kinds, bursts, impact, drawing |
| 021 | 021-vr.md | two eyes, headsets, controllers, the border to OpenXR |
| 022 | 022-opengl.md | OpenGL 3.3 and ES 3.0 renderer for old PCs and phones |
| 023 | 023-glass-and-decals.md | glass that bends and frosts, painted boxes |
| 024 | 024-boards.md | sharp windows and signs that stand in the world |
| 025 | 025-gl-kit.md | OpenGL 3.3 building blocks for games with their own shaders |
| 026 | 026-metal.md | Metal renderer for Macs |
| 027 | 027-shared-raster.md | What OpenGL and Metal share: passes, shader formulas, render scale. How to add a feature once |
| 028 | 028-panes.md | split screen, maps with an orthographic lens, wide views with the Panini lens, camera pictures on materials |
| 029 | 029-sheet.md | sprites, shapes and text over the picture, drawn on the GPU |
| 030 | 030-hair.md | hair, fur and wool made of strands |
| 031 | 031-large-worlds.md | worlds without edges: exact places, shifting origin, true size planets, landing |
| 032 | 032-character.md | third-person person: movement, camera, live animation, falling, mannequin |
| 033 | 033-direct-light.md | cheap picture without rays, shadow maps, single ray effects on top |
| 034 | 034-strategy-worlds.md | painted models, blended ground, tints, shroud, ruts |
| 035 | 035-navigation.md | ways for characters moved by the computer: walkable ground, search, avoidance, simple behaviour |
| 037 | 037-spatial-audio.md | sound around the head, walls, doors, echo, voices |
| 038 | 038-vendor-upscalers.md | FSR and XeSS: libraries, inputs, render sizes, measured cost |
| 039 | 039-pacing.md | low latency, frame limit, frame generation |
| 040 | 040-android.md | Android: entry, life cycle, package script, emulator, tile-based GPUs |
| 041 | 041-web.md | programs in a browser: WebAssembly, WebGL 2, WebGPU, downloads, packs, what is missing |
| 042 | 042-breaking.md | shards, seams, breakable walls, panes and crates |
| 043 | 043-rooms.md | closed rooms at night: finishes, torch, lamp shadow maps |
| 044 | 044-screen-effects.md | full-screen effects written by the game |
| 045 | 045-vehicles.md | cars: springs, tyres, drive, brakes |
| 046 | 046-smoke.md | smoke, fire and explosions as simulated gas |
| 047 | 047-soft-bodies.md | jelly, rubber and metal that dents |
| 048 | 048-cutscenes.md | timeline of cameras, clips, sounds and events |
| 049 | 049-water.md | water that pours, fills vessels and carries things |
| 050 | 050-video.md | clips on screens and in the interface |
| 051 | 051-faces.md | lips that follow speech, recorded expressions |
| 052 | 052-scripts.md | Arabic, Hindi and other joined scripts, fallback fonts |
| 053 | 053-open-worlds.md | tiles around the eye, roads, rules for plants |
| 054 | 054-virtual-textures.md | pages of large textures in fixed memory |
| 055 | 055-virtual-geometry.md | patches of huge models in fixed memory |
| 056 | 056-baked-light.md | light that bounces, prepared for renderers without rays |
| 057 | 057-multiplayer.md | server and players: snapshots, prediction, correction, delivery |
| 058 | 058-rollback.md | players without a server: rollback, lockstep, hashes |
| 059 | 059-sealed-links.md | encrypted packets: keys, handshake, floods |
| 060 | 060-rooms.md | finding players: codes, lists, routers, local network |
| 061 | 061-interface.md | interface: widgets, tree, touch, pictures, looks, layout check |
| 062 | 062-music.md | compressed music: loops, layers, changes on the bar, ducking |
| 063 | 063-actions.md | actions instead of keys, chosen by the player |
| 064 | 064-saves.md | save slots: damage, versions, writing in the background |
| 065 | 065-phrases.md | translations: values, plural forms, numbers, the language of the player |
| 066 | 066-ropes.md | ropes that carry, tear and are cut |
| 067 | 067-digging.md | ground that can be dug, filled, painted and saved |
| 068 | 068-voice.md | voice chat: microphone, gate, codec, lost packets |
| 069 | 069-crash-reports.md | what a game leaves behind when it falls |
| 070 | 070-packing.md | one command packs a game for Linux, Windows and Android |
| 073 | 073-joints.md | hinges, sliders, springs, motors, limits, breaking |
| 074 | 074-stills.md | pictures rendered without a time limit: path settings, noise, linear light |
| 075 | 075-rules.md | facts and rules as text for quests, dialogues and decisions |
| 076 | 076-app.md | optional main loop: fixed steps, commands, orderly end, loops of your own |
| 077 | 077-splats.md | scanned places made of Gaussian splats |
| 078 | 078-reordering.md | sorting the rays of path-traced pictures by material on cards that can |
| 079 | 079-eyes.md | eyeballs with a bent view through the cornea, a pupil and lamp reflections |
| 080 | 080-minds.md | behaviour of characters as text: conditions, wishes, deeds |
| 081 | 081-patterns.md | new maps that look like a drawn one |
| 082 | 082-zones.md | who enters a place, which bodies meet |
| 083 | 083-world.md | entities of a world shown by any renderer |
| 084 | 084-virtual-shadows.md | sun shadows of direct light in pages that are kept, at the sharpness of the pixel |
| 085 | 085-accessibility.md | contrast of colours, what helps players who see, hear or move differently |
| 086 | 086-updates-and-mods.md | signed updates of packs that carry only what changed, code of strangers in a sandbox |
| - | decisions.md | choices made, open questions |
| - | research.md | papers and talks by topic, with priority |
| - | safety.md | invariants behind `unsafe` |

Specs state intent and contracts, not code that can be read from the source. New spec: next free id, sections Goal, Design, Acceptance, and a row here.
