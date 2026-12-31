# 019 Lamps

## Goal
Many local lights of every usual kind, lit by day and by night, for a cost that follows the lamps in reach of a surface and not the lamps in the scene.

## Design
- `SceneDesc::lamps` holds `Lamp`: a point with position, radius, color, `bulb` (size of the source, softens shadows) and `clearance` (distance around it that casts no shadow). `night_only` makes it follow the darkness like the older `SceneDesc::lights`, which keep their meaning.
- `spot` makes a cone with half angles in radians and an optional cookie, a material whose albedo colors the cone. `panel` makes a rectangle that shines to one side. `profile` names an entry of `SceneDesc::profiles`, a `LightProfile` read from an IES file or made from a function.
- A material with `MaterialFlags::LIGHT` makes every still or guided mesh that uses it a light source. Its light is `color * emissive`, triangles are picked by area. The mesh must belong to the loaded scene. `set_material` changes brightness and reach, also from dark to lit, and removing the instance removes its light.
- A material with `MaterialFlags::LIT` only looks lit: it shows `color * emissive`, lights nothing and costs no light samples. Use it for lamp glass, signs and screens next to a `Lamp` that gives the real light.
- Color is radiance at one meter for a point. A panel with the color `radiance * area / PI` equals a mesh of the same radiance.
- `Renderer::set_lamp`, `add_lamp` and `remove_lamp` work while the scene runs. The ids are those of `SceneDesc::lamps`, places for new ones come from `SceneRoom::lamps`. A color of zero turns a lamp off.

## Lookup
- A tree of boxes around the reach of each lit lamp is built on the CPU, only in frames where a lamp moved, and walked without a stack: every node knows what follows it when it is missed.
- Surfaces, bounces, reflections, fog and the path tracer all take their lamps from this walk. One lamp is chosen by its unshadowed light and gets one shadow ray.
- Up to 32 lamps in reach are looked at one by one. Where more reach a point, eight are drawn by going down the tree from its root, at each node by the power and the distance of what is below, and one of the eight is chosen by its unshadowed light. The cost then hardly follows the number of lamps. The path tracer always looks at all of them, so it can judge the result.
- Lamps keep their index for life, so stored reservoirs stay valid when others come and go.

## Light in rooms
In scenes with a lamp that shines by day, the last bounce tests whether it sees the sky, and rough surfaces do not reflect more sky than the light that reaches them, in the color of that light. A surface found in the light of the last frame already holds its lamps, so they are not added again. Other scenes keep the cheaper guess.

## Kept light
Surfaces seen only in a mirror or through glass have no light from the last frame. In scenes with lamps their bounced light is kept in the world, so it neither flickers nor differs between two eyes.
- A cell is 0.25 m wide up to 8 m from the eye and doubles with each doubling of the distance, one for each of six directions. A place reads the four cells around it and blends them.
- A cell holds a running mean of 48 samples. Until a place has 32 it takes one more on each visit, later one visit in ten does. A sample is one bounce that reads the kept light where it lands, so further bounces follow by themselves.
- 65 536 cells of 16 bytes, 1 MB, made with a scene that has lamps. A cell nobody renewed for 600 frames may be taken. Two writers of a cell may lose a sample, never more.
- Such surfaces take up to three lamps with a shadow ray each, so the panel of the next room, hidden by a wall, does not make them flicker.

## Limits
- Renderers without traced light add every lamp in reach, without this drawing.
- 4096 lamps and shining meshes together, 64 bytes each, 64 for the tree and 16 for each node to draw from.
- Shining meshes must be scaled evenly for their brightness to be exact. They and panels do not light the fog.
- Lamps give no highlight of their own on rough surfaces. Shiny ones show shining meshes by reflection.
- Glare around lamps is drawn for `SceneDesc::lights` only.

## Cost
RTX 3060 Ti, 1280x720, native resolution, lamps with a reach of 7 m spread over 120 by 105 m. 10 lamps: 3.6 ms of GPU time for the whole frame, 0.76 ms of it lighting. 1000 lamps, about a dozen in reach of every point: 5.8 ms and 2.4 ms. Moving all 1000 every frame adds 0.06 ms of CPU time.

Lamps that all reach each other (`--crowded`), measured while other programs also used the card, so only the ratios count: 30, 300 and 3000 lamps take 13.4, 29.2 and 40.4 ms for the frame. 3000 cost 3.0 times as much as 30, before the drawing 8.2 times. Brightness is 0.997 of the path tracer. The spread 1000 lamps cost the same as before within 2 %.

## Acceptance
`cargo run --release -p thrust-render --example lamps -- --validation` compares every kind with the path tracer, a glowing square with an equal panel, and 10 lamps with 1000.
