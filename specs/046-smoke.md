# 046 Simulated smoke and fire

## Goal
Smoke, fire and explosions that move as gas: they flow around the scene, burn, cool and cast shadows. The plumes of `set_volumes` are drawn from noise and stay the cheap choice for many small sources.

## Interface
- `Renderer::add_smoke(gpu, &SmokeDesc)` makes a box in the world and returns its number, `remove_smoke` frees it. At most 4 boxes (`MOST_SMOKE_BOXES`).
- `Renderer::feed_smoke(box, &[SmokeSource])` sets what flows in from now on, at most 16 sources (`MOST_SMOKE_SOURCES`). A source has a place, a radius, a velocity, and smoke, heat and fuel per second. An explosion is a source with much fuel and heat that is fed for about a tenth of a second.
- `SmokeDesc`: `low` corner, `cells` (multiples of 8, up to 256 on a side and 2 million in all), size of a `cell` in metres, colour, `glow`, `rise` of hot gas, `weight` of smoke, `cooling`, `fading`, `burning` speed, `soot` from fuel, `wind`, `turbulence`, `curl`.
- Fire is drawn bright but lights nothing by itself: the game puts a lamp there, as the `smoke` example does.

## Simulation
One step for each frame, never longer than 1/30 s, on the GPU:
1. `smoke_solid`: rays along the three axes find walls between cells, one ray to the sun finds cells in shadow. An eighth of the slices is refreshed each frame, so moving things are seen within 8 frames.
2. Move: speeds on cell faces and matter are carried back along the flow. Heat lifts, smoke weighs down, noise and curl keep small swirls alive. Fuel burns into heat and soot and the gas expands.
3. Pressure: 14 red-black sweeps with over-relaxation, starting from the last frame. The sides of the box are open.
4. Shine: smoke, heat, sunlight through the smoke and the shadow flag go into a 2D atlas of slices.

Camera, glass, reflections, shadows on the scene and the path tracer read the same atlas in `volumes.slang`.

## Cost and limits
- 52 bytes for each cell. The box of the example, 96x72x64 cells of 8 cm, takes 23 MB.
- That box costs 1.4 ms to simulate and about 0.6 ms to draw at 1280x720 on an RTX 3060 Ti.
- A box sleeps when its sources have been empty long enough for the smoke to fade: no pass and no cost, only memory.
- Smoke that leaves the box is gone. Smoke does not pass from box to box.
- Things thinner than a cell stop the flow, but gaps narrower than a cell may close or leak.
- Needs ray tracing. Not in rooms, studio or the raster renderers.

## Acceptance
`cargo run --release -p thrust-render --example smoke -- --check --validation`: smoke spreads under a plate and around a ball, the picture matches the path tracer, and the smoke fades until the box sleeps.
