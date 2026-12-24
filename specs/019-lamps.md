# 019 Lamps

## Goal
Many local lights of every usual kind, lit by day and by night, for a cost that follows the lamps in reach of a surface and not the lamps in the scene.

## Design
- `SceneDesc::lamps` holds `Lamp`: a point with position, radius, color, `bulb` (size of the source, softens shadows) and `clearance` (distance around it that casts no shadow). `night_only` makes it follow the darkness like the older `SceneDesc::lights`, which keep their meaning.
- `spot` makes a cone with half angles in radians and an optional cookie, a material whose albedo colors the cone. `panel` makes a rectangle that shines to one side. `profile` names an entry of `SceneDesc::profiles`, a `LightProfile` read from an IES file or made from a function.
- A material with `MaterialFlags::LIGHT` makes every still or guided mesh that uses it a light source. Its light is `color * emissive`, triangles are picked by area. The mesh must belong to the loaded scene. `set_material` changes brightness and reach, also from dark to lit, and removing the instance removes its light.
- Color is radiance at one meter for a point. A panel with the color `radiance * area / PI` equals a mesh of the same radiance.
- `Renderer::set_lamp`, `add_lamp` and `remove_lamp` work while the scene runs. The ids are those of `SceneDesc::lamps`, places for new ones come from `SceneRoom::lamps`. A color of zero turns a lamp off.

## Lookup
- A tree of boxes around the reach of each lit lamp is built on the CPU, only in frames where a lamp moved, and walked without a stack: every node knows what follows it when it is missed.
- Surfaces, bounces, reflections, fog and the path tracer all take their lamps from this walk. One lamp is chosen by its unshadowed light and gets one shadow ray.
- Lamps keep their index for life, so stored reservoirs stay valid when others come and go.

## Light in rooms
In scenes with a lamp that shines by day, the last bounce tests whether it sees the sky, and rough surfaces do not reflect more sky than the light that reaches them, in the color of that light. A surface found in the light of the last frame already holds its lamps, so they are not added again. Other scenes keep the cheaper guess.

## Limits
- 4096 lamps and shining meshes together, 64 bytes each and 64 for the tree.
- Shining meshes must be scaled evenly for their brightness to be exact. They and panels do not light the fog.
- Lamps give no highlight of their own on rough surfaces. Shiny ones show shining meshes by reflection.
- Glare around lamps is drawn for `SceneDesc::lights` only.

## Cost
RTX 3060 Ti, 1280x720, native resolution, lamps with a reach of 7 m spread over 120 by 105 m. 10 lamps: 3.6 ms of GPU time for the whole frame, 0.76 ms of it lighting. 1000 lamps, about a dozen in reach of every point: 5.8 ms and 2.4 ms. Moving all 1000 every frame adds 0.06 ms of CPU time.

## Acceptance
`cargo run --release -p thrust-render --example lamps -- --validation` compares every kind with the path tracer, a glowing square with an equal panel, and 10 lamps with 1000.
