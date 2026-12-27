# 020 Particles

## Goal
Sparks, debris, magic, dust and tracers in large numbers, simulated and drawn on the GPU from a fixed pool, with nothing to pay while there are none. Smoke and fog stay with volume emitters (004).

## Design
- `SceneDesc::particles` holds the kinds (at most 64) and the capacity (at most 1 048 576, 48 bytes each). A `ParticleKind` describes look and motion: shape, color and size from birth to death, glow, opacity, gravity, drag, wind, impact, stretch, spin, fade.
- `Renderer::burst` starts particles of one kind in a cone around a direction. A stream is a burst in every frame, its particles are spread over the time of the frame. `set_particle_kind` changes a kind while particles live.
- The pool is a ring. The CPU knows the place of every burst, so there is no counter to read back. When the ring is full the oldest particles are replaced. When the last one has died the ring starts over and all passes stop.
- Impact is found with a short ray through the scene, so particles hit moving and added meshes too: `Pass`, `Vanish`, `Stick`, `Bounce(share of speed kept)`.
- Particles with opacity take sun, sky and lamps where they are, refreshed every fourth frame. Glow is added on top and needs no light.
- `ParticleShape::Puff` is a soft cloud for tyre smoke and dust: noise eats it away from the rim as it ages. Puffs are not sorted, so keep their opacity low.
- They are drawn by a vertex shader over the composed picture at internal resolution, before upscaling. Covered pixels tell the temporal filter to forget their history, so there are no trails.

## Extras
`SceneDesc::particle_extras` turns on what costs more. All limits are fixed when the scene loads, and what is left out costs nothing.
- `traced`: every particle gets a box in the ray structure, built again each frame. Rays pass through a soft ball, or a capsule for stretched ones. So particles with opacity throw shadows from the sun and lamps, and all are seen in mirrors, water, glass and by the path tracer. The mask of these boxes is 128, ordinary rays never meet them. Shadow rays are sent only while a kind with opacity is alive.
- `lamps`: up to 64 lamps made of glowing particles. Bursts of one kind that start within a metre of each other share a lamp. Each frame the GPU adds up light, middle and width of its particles, so the lamp moves, flickers and has soft shadows. The CPU keeps bounds around it that a steady fire does not change. Such lamps do not count as indoor light.
- `trails`: how many particles of kinds with `trail` leave a ribbon behind, that many seconds long, from 8 remembered places.
- `models`: how many particles of kinds with `model` are drawn as that mesh. They are ordinary instances placed by the GPU, with light, shadows, reflections and motion vectors. `size` scales the mesh, `spin` turns it. They bounce off the scene, not off each other.

Without rays, in `thrust-gl` and `thrust-metal`, the same fields give a simpler version of each (`022-opengl.md`). `thrust_scene::Glows` decides for all renderers which bursts share a lamp.

## Errors
`render.room` for more kinds, capacity or bursts than allowed (256 bursts a frame), `render.unknown` for a kind that does not exist or a model that is no still mesh of the scene.

## Limits
- One vertex shader for every card. 100 000 particles take 0.165 ms to draw on an RTX 3060 Ti, a mesh shader took 0.122 ms.
- Not sorted. Glowing particles do not need it, overlapping opaque ones may show in the wrong order.
- Without `traced` only glowing particles are mirrored, and only in water, and the path tracer does not see any.
- For rays chips are round. Trails are not seen by rays. Without hardware rays there are no shadows and mirrors of particles, lamps and trails and models remain.
- A lamp of particles is one soft point, a wide fire lights things inside it too evenly.
- A resting model keeps the turn it stopped with, it does not fall flat.
- A resting particle does not follow the object it lies on.

## Cost
RTX 3060 Ti, 1280x720, 100 000 alive and 1000 new each frame: 0.14 ms of GPU time for sparks and 0.17 ms for lit chips, both bouncing. No passes and no cost with an empty pool.

Extras, whole frame in the same place, measured alone:

| Particles | Without | With |
|---|---|---|
| 57 600 chips, `traced` | 3.79 ms | 5.33 ms, 0.46 of it for the boxes |
| 57 600 flames, 8 of 16 `lamps` | 4.37 ms | 5.32 ms |
| 9 600 `trails` | | 0.46 ms |
| 9 600 bricks as `models` | | 0.27 ms to build the scene for rays |

The same in `thrust-gl`, `embers --measure`, 3 shadow cascades, GPU time and CPU time of the whole frame:

| Particles | Without | With |
|---|---|---|
| 57 600 flames, `lamps` | 1.90 and 0.19 ms | 1.93 and 0.44 ms |
| 57 600 chips, `traced` | 1.00 and 0.31 ms | 1.15 and 0.32 ms |
| 9 600 `trails` | 0.44 and 0.14 ms | 0.95 and 0.15 ms |
| 1 920 bricks as `models` | | 0.57 and 0.37 ms |

## Acceptance
`cargo run --release -p thrust-render --example particles -- --validation`: particles appear and leave the picture as it was, an empty pool has no passes, the limits hold, no validation messages.

`--example floating` compares fire, shadows of chips and smoke, and bricks with the path tracer: mean difference 3.0, 2.1 and 2.6 of 255. `--cost` gives the table above.
