# 020 Particles

## Goal
Sparks, debris, magic, dust and tracers in large numbers, simulated and drawn on the GPU from a fixed pool, with nothing to pay while there are none. Smoke and fog stay with volume emitters (004).

## Design
- `SceneDesc::particles` holds the kinds (at most 64) and the capacity (at most 1 048 576, 48 bytes each). A `ParticleKind` describes look and motion: shape, color and size from birth to death, glow, opacity, gravity, drag, wind, impact, stretch, spin, fade.
- `Renderer::burst` starts particles of one kind in a cone around a direction. A stream is a burst in every frame, its particles are spread over the time of the frame. `set_particle_kind` changes a kind while particles live.
- The pool is a ring. The CPU knows the place of every burst, so there is no counter to read back. When the ring is full the oldest particles are replaced. When the last one has died the ring starts over and all passes stop.
- Impact is found with a short ray through the scene, so particles hit moving and added meshes too: `Pass`, `Vanish`, `Stick`, `Bounce(share of speed kept)`.
- Particles with opacity take sun, sky and lamps where they are, refreshed every fourth frame. Glow is added on top and needs no light.
- They are drawn by a vertex shader over the composed picture at internal resolution, before upscaling. Covered pixels tell the temporal filter to forget their history, so there are no trails.

## Errors
`render.room` for more kinds, capacity or bursts than allowed (256 bursts a frame), `render.unknown` for a kind that does not exist.

## Limits
- One vertex shader for every card. 100 000 particles take 0.165 ms to draw on an RTX 3060 Ti, a mesh shader took 0.122 ms.
- Not sorted. Glowing particles do not need it, overlapping opaque ones may show in the wrong order.
- Only glowing particles are mirrored, and only in water. Not visible in the path tracer, no shadows, no light of their own. Use a lamp (019) for a flash.
- A resting particle does not follow the object it lies on.

## Cost
RTX 3060 Ti, 1280x720, 100 000 alive and 1000 new each frame: 0.14 ms of GPU time for sparks and 0.17 ms for lit chips, both bouncing. No passes and no cost with an empty pool.

## Acceptance
`cargo run --release -p thrust-render --example particles -- --validation`: particles appear and leave the picture as it was, an empty pool has no passes, the limits hold, no validation messages.
